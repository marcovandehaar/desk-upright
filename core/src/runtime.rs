//! The runtime: drives the Connection manager and Posture engine from a real (or simulated) Device,
//! carries out their effects, persists Settings and Statistics, and pushes the view state to the
//! shell. All decisions live in the two state machines; this only moves data between them and I/O.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use futures::stream::{BoxStream, StreamExt};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::clock::Clock;
use crate::connection::{ConnState, ConnectionManager, Effect, Input};
use crate::device::{Advert, Device, DeviceCommand, DeviceEvent, DeviceId, Link};
use crate::posture::PostureEngine;
use crate::store::{Settings, Store};
use crate::view::{self, ViewState};

/// What the user asked for, from the tray, puck, flyout or settings.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Intent {
    Connect,
    Disconnect,
    StopLooking,
    Cancel,
    Pick(String),
    Forget,
    Calibrate,
    DismissReminder,
    SetVibration(bool),
    SetDelay(u16),
    SetStartWithWindows(bool),
    SetConnectAutomatically(bool),
    SetIndicatorShown(bool),
    SetPuckPosition((f64, f64)),
    /// Disconnect cleanly, save, and exit.
    Quit,
}

/// The windowing side of the app.
pub trait Shell: Send + 'static {
    fn show(&self, view: &ViewState);
    fn set_start_with_windows(&self, on: bool) -> anyhow::Result<()>;
    /// Everything is saved and the Device released: exit now.
    fn exit(&self);
}

/// View updates driven by the Posture angle are throttled to this rate; the Device sends 64 Hz.
const FRAME: Duration = Duration::from_millis(33);
const TICK: Duration = Duration::from_millis(250);
const SAVE_EVERY: Duration = Duration::from_secs(60);
/// A gap between ticks this large means the PC was asleep.
const SLEPT: Duration = Duration::from_secs(5);

enum Io {
    Intent(Intent),
    Advert(Advert),
    Event(u64, DeviceEvent),
    LinkEnded(u64),
    Connected { attempt: u64, link: Box<dyn Link> },
    ConnectFailed { attempt: u64, error: String },
    CommandDone(DeviceCommand, bool),
}

pub struct Runtime<D: Device, S: Shell> {
    device: Arc<D>,
    shell: S,
    store: Store,
    settings: Settings,
    cm: ConnectionManager,
    engine: PostureEngine,
    started: Instant,
    tx: mpsc::UnboundedSender<Io>,
    rx: mpsc::UnboundedReceiver<Io>,
    scan: Option<JoinHandle<()>>,
    connecting: Option<JoinHandle<()>>,
    link: Option<Arc<dyn Link>>,
    /// Identifies the current link's events so a stale stream's leftovers are ignored.
    link_gen: u64,
    pump: Option<JoinHandle<()>>,
    last_view: Option<ViewState>,
    last_emit: Instant,
    flush_at: Option<tokio::time::Instant>,
}

/// Sends intents into a running [`Runtime`].
#[derive(Clone)]
pub struct Handle(mpsc::UnboundedSender<Io>);

impl Handle {
    pub fn send(&self, intent: Intent) {
        let _ = self.0.send(Io::Intent(intent));
    }
}

impl<D: Device, S: Shell> Runtime<D, S> {
    pub fn new(device: D, shell: S, store: Store) -> (Self, Handle) {
        let settings = store.load_settings();
        let engine = PostureEngine::with_statistics(store.load_statistics());
        let cm = ConnectionManager::new(settings.remembered_device.clone());
        let (tx, rx) = mpsc::unbounded_channel();
        let handle = Handle(tx.clone());
        let rt = Self {
            device: Arc::new(device),
            shell,
            store,
            settings,
            cm,
            engine,
            started: Instant::now(),
            tx,
            rx,
            scan: None,
            connecting: None,
            link: None,
            link_gen: 0,
            pump: None,
            last_view: None,
            last_emit: Instant::now() - FRAME,
            flush_at: None,
        };
        (rt, handle)
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    fn clock(&self) -> Clock {
        Clock::new(self.started.elapsed(), chrono::Local::now().naive_local())
    }

    pub async fn run(mut self) {
        let now = self.clock();
        let effects = self.cm.start(self.settings.connect_automatically, now.mono);
        self.apply(effects).await;
        self.present(true);

        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut save = tokio::time::interval(SAVE_EVERY);
        save.tick().await;
        let mut last_wall = SystemTime::now();

        loop {
            let flush = self.flush_at;
            tokio::select! {
                Some(io) = self.rx.recv() => {
                    if let Io::Intent(Intent::Quit) = io {
                        self.quit().await;
                        return;
                    }
                    self.handle(io).await;
                    self.present(false);
                }
                _ = tick.tick() => {
                    let wall = SystemTime::now();
                    let slept = wall.duration_since(last_wall).unwrap_or_default() > SLEPT;
                    last_wall = wall;
                    if slept {
                        self.conn(Input::Resumed).await;
                    }
                    let now = self.clock();
                    self.engine.tick(now);
                    self.conn(Input::Tick).await;
                    self.send_commands();
                    self.present(true);
                }
                _ = save.tick() => self.save_statistics(),
                _ = async { tokio::time::sleep_until(flush.unwrap()).await }, if flush.is_some() => {
                    self.flush_at = None;
                    self.present(true);
                }
            }
        }
    }

    async fn handle(&mut self, io: Io) {
        let now = self.clock();
        match io {
            Io::Intent(i) => self.intent(i).await,
            Io::Advert(a) => self.conn(Input::Advert(a)).await,
            Io::Event(gen, ev) if gen == self.link_gen => {
                if ev == DeviceEvent::Disconnected {
                    self.drop_link(false);
                    self.conn(Input::LinkDropped).await;
                    return;
                }
                if let DeviceEvent::Charging(on) = ev {
                    self.conn(Input::OnCharger(on)).await;
                } else {
                    self.conn(Input::Notification).await;
                }
                self.engine.on_device(ev, now);
                self.send_commands();
            }
            Io::LinkEnded(gen) if gen == self.link_gen && self.link.is_some() => {
                self.drop_link(false);
                self.conn(Input::LinkDropped).await;
            }
            Io::Event(..) | Io::LinkEnded(_) => {}
            Io::Connected { attempt, link } => {
                self.connecting = None;
                let expected = matches!(self.cm.state(), ConnState::Connecting(_) | ConnState::Reconnecting(_));
                if expected {
                    self.adopt(link);
                    self.conn(Input::ConnectSucceeded { attempt }).await;
                }
                if !matches!(self.cm.state(), ConnState::Connected(_)) {
                    // Stale or cancelled: let the Device go.
                    self.drop_link(true);
                }
            }
            Io::ConnectFailed { attempt, error } => {
                eprintln!("connect attempt {attempt} failed: {error}");
                self.connecting = None;
                self.conn(Input::ConnectFailed { attempt }).await;
            }
            Io::CommandDone(cmd, ok) => self.engine.command_finished(cmd, ok, now),
        }
    }

    async fn intent(&mut self, i: Intent) {
        let now = self.clock();
        match i {
            Intent::Connect => self.conn(Input::Connect).await,
            Intent::Disconnect => self.conn(Input::Disconnect).await,
            Intent::StopLooking => self.conn(Input::StopLooking).await,
            Intent::Cancel => self.conn(Input::Cancel).await,
            Intent::Pick(id) => self.conn(Input::Pick(DeviceId(id))).await,
            Intent::Forget => self.conn(Input::Forget).await,
            Intent::Calibrate => self.engine.calibrate(now),
            Intent::DismissReminder => self.engine.dismiss_reminder(),
            Intent::SetVibration(on) => self.engine.set_vibration(on, now),
            Intent::SetDelay(s) => self.engine.set_delay(s, now),
            Intent::SetStartWithWindows(on) => match self.shell.set_start_with_windows(on) {
                Ok(()) => {
                    self.settings.start_with_windows = on;
                    self.save_settings();
                }
                // The setting stays as it was, so the switch turns back by itself.
                Err(e) => eprintln!("couldn't change Start with Windows: {e:#}"),
            },
            Intent::SetConnectAutomatically(on) => {
                self.settings.connect_automatically = on;
                self.save_settings();
            }
            Intent::SetIndicatorShown(on) => {
                self.settings.indicator_shown = on;
                self.save_settings();
            }
            Intent::SetPuckPosition(p) => {
                self.settings.puck_position = Some(p);
                self.save_settings();
            }
            Intent::Quit => {}
        }
        self.send_commands();
    }

    /// Feed the Connection manager, start or end the Posture session on entering or leaving
    /// Connected, and carry out the effects.
    async fn conn(&mut self, input: Input) {
        let now = self.clock();
        let was = matches!(self.cm.state(), ConnState::Connected(_));
        let effects = self.cm.handle(input, now.mono);
        let is = matches!(self.cm.state(), ConnState::Connected(_));
        if !was && is {
            self.engine.session_started(now);
        }
        if was && !is {
            self.engine.session_ended(now);
            self.save_statistics();
        }
        self.apply(effects).await;
    }

    async fn apply(&mut self, effects: Vec<Effect>) {
        for e in effects {
            match e {
                Effect::StartScan => self.start_scan(),
                Effect::StopScan => {
                    if let Some(s) = self.scan.take() {
                        s.abort();
                    }
                }
                Effect::Connect { id, attempt } => {
                    self.drop_link(true);
                    if let Some(c) = self.connecting.take() {
                        c.abort();
                    }
                    let device = self.device.clone();
                    let tx = self.tx.clone();
                    self.connecting = Some(tokio::spawn(async move {
                        let msg = match device.connect(&id).await {
                            Ok(link) => Io::Connected { attempt, link },
                            Err(e) => Io::ConnectFailed { attempt, error: format!("{e:#}") },
                        };
                        let _ = tx.send(msg);
                    }));
                }
                Effect::AbortConnect => {
                    if let Some(c) = self.connecting.take() {
                        c.abort();
                    }
                    self.drop_link(true);
                }
                Effect::Disconnect => self.release().await,
                Effect::Remember(id) => {
                    self.settings.remembered_device = id;
                    self.save_settings();
                }
            }
        }
    }

    fn start_scan(&mut self) {
        if let Some(s) = self.scan.take() {
            s.abort();
        }
        let device = self.device.clone();
        let tx = self.tx.clone();
        self.scan = Some(tokio::spawn(async move {
            loop {
                match device.scan().await {
                    Ok(mut adverts) => {
                        while let Some(a) = adverts.next().await {
                            if tx.send(Io::Advert(a)).is_err() {
                                return;
                            }
                        }
                    }
                    Err(e) => eprintln!("scan failed: {e:#}"),
                }
                // The radio may be off or busy; try again shortly. Looking has no time limit.
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }));
    }

    fn adopt(&mut self, mut link: Box<dyn Link>) {
        self.drop_link(true);
        self.link_gen += 1;
        let gen = self.link_gen;
        let events: BoxStream<'static, DeviceEvent> = link.events();
        let tx = self.tx.clone();
        self.pump = Some(tokio::spawn(async move {
            let mut events = events;
            while let Some(ev) = events.next().await {
                if tx.send(Io::Event(gen, ev)).is_err() {
                    return;
                }
            }
            let _ = tx.send(Io::LinkEnded(gen));
        }));
        self.link = Some(Arc::from(link));
    }

    /// Forget the current link; with `release`, disconnect it in the background.
    fn drop_link(&mut self, release: bool) {
        self.link_gen += 1;
        if let Some(p) = self.pump.take() {
            p.abort();
        }
        if let Some(link) = self.link.take() {
            if release {
                tokio::spawn(async move {
                    let _ = tokio::time::timeout(Duration::from_secs(5), link.disconnect()).await;
                });
            }
        }
    }

    /// Disconnect and wait for it, so the Device is free for the phone app.
    async fn release(&mut self) {
        self.link_gen += 1;
        if let Some(p) = self.pump.take() {
            p.abort();
        }
        if let Some(link) = self.link.take() {
            let _ = tokio::time::timeout(Duration::from_secs(5), link.disconnect()).await;
        }
    }

    fn send_commands(&mut self) {
        let commands = self.engine.take_commands();
        if commands.is_empty() {
            return;
        }
        let Some(link) = self.link.clone() else {
            let now = self.clock();
            for c in commands {
                self.engine.command_finished(c, false, now);
            }
            return;
        };
        let tx = self.tx.clone();
        tokio::spawn(async move {
            for c in commands {
                let ok = match tokio::time::timeout(Duration::from_secs(10), link.send(c)).await {
                    Ok(Ok(())) => true,
                    Ok(Err(e)) => {
                        eprintln!("{c:?} failed: {e:#}");
                        false
                    }
                    Err(_) => false,
                };
                let _ = tx.send(Io::CommandDone(c, ok));
            }
        });
    }

    /// Push the view state if it changed, at most once per frame unless `now` forces it.
    fn present(&mut self, force: bool) {
        let elapsed = self.last_emit.elapsed();
        if !force && elapsed < FRAME {
            if self.flush_at.is_none() {
                self.flush_at = Some(tokio::time::Instant::now() + (FRAME - elapsed));
            }
            return;
        }
        let now = self.clock();
        let snap = self.engine.active().then(|| self.engine.snapshot(now));
        let v = view::build(&self.cm.state(), snap.as_ref(), self.engine.statistics(), &self.settings, now.local.date());
        if self.last_view.as_ref() != Some(&v) {
            self.shell.show(&v);
            self.last_view = Some(v);
            self.last_emit = Instant::now();
        }
    }

    fn save_settings(&self) {
        if let Err(e) = self.store.save_settings(&self.settings) {
            eprintln!("couldn't save settings: {e}");
        }
    }

    fn save_statistics(&self) {
        if let Err(e) = self.store.save_statistics(self.engine.statistics()) {
            eprintln!("couldn't save statistics: {e}");
        }
    }

    async fn quit(&mut self) {
        let now = self.clock();
        if self.engine.active() {
            self.engine.session_ended(now);
        }
        if let Some(s) = self.scan.take() {
            s.abort();
        }
        if let Some(c) = self.connecting.take() {
            c.abort();
        }
        self.release().await;
        self.save_statistics();
        self.save_settings();
        self.shell.exit();
    }
}
