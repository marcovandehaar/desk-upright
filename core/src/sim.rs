//! Simulated Device (spec §3): a small emulation of GO 2 firmware behind the Device seam, for
//! `--simulate` and UI work without hardware. A random walk (or a fixed lean) drives the angle; the
//! "firmware" judges Posture against its Calibration, buzzes after the delay, calibrates in ~1.7 s,
//! pauses on the charger, and can drop the link, be held by the phone app, or be taken off.

use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use futures::stream::{self, BoxStream, StreamExt};
use serde::Deserialize;
use tokio::sync::mpsc;

use crate::device::{Advert, Battery, CalibrationState, Device, DeviceCommand, DeviceEvent, DeviceId, Link, RawPosture};

const MAIN_ID: &str = "SIM-GO2-1";
const SECOND_ID: &str = "SIM-GO2-2";
const HZ: u64 = 64;

/// Dev control surface commands.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum SimControl {
    /// Sit upright (stops the random walk).
    Sit,
    /// Slouch past the threshold (stops the random walk).
    Slouch,
    /// Random walk on or off.
    Walk(bool),
    /// Lean to this many degrees past upright (stops the random walk).
    Lean(f32),
    Charger(bool),
    /// Drop the link as if out of range for a moment.
    Drop,
    /// The phone app holds the Device: it stops advertising and can't be connected.
    PhoneHolds(bool),
    /// Take the Device off (lying on the desk).
    Worn(bool),
    Battery(u8),
    /// A second GO 2 in range, to exercise the picker.
    SecondDevice(bool),
    /// The Device refuses every write (Calibrate, Vibration, delay), to exercise the revert.
    FailWrites(bool),
}

/// Read-only summary for the control surface.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SimStatus {
    pub angle: f32,
    pub upright: f32,
    pub threshold: f32,
    pub walk: bool,
    pub charging: bool,
    pub worn: bool,
    pub phone_holds: bool,
    pub second_device: bool,
    pub fail_writes: bool,
    pub battery: u8,
    /// The firmware's own verdict: upright | slouching | buzzing.
    pub posture: &'static str,
    /// notCalibrated | calibrating | calibrated (as `bac2` reports it).
    pub calibration: &'static str,
    pub vibration: bool,
    /// Vibration delay in seconds.
    pub delay: u16,
    /// Visible to a scan: not connected, not held by the phone, not just released.
    pub advertising: bool,
    pub connected: bool,
}

struct World {
    rng: u64,
    angle: f32,
    side: f32,
    target: f32,
    walk: bool,
    next_switch: Instant,
    upright: f32,
    calibrated: bool,
    calibrating_until: Option<Instant>,
    charging: bool,
    worn: bool,
    phone_holds: bool,
    second: bool,
    fail_writes: bool,
    battery: u8,
    vibration: bool,
    delay: u16,
    link: Option<mpsc::UnboundedSender<DeviceEvent>>,
    unavailable_until: Option<Instant>,
    raw: RawPosture,
    slouch_since: Option<Instant>,
    buzz_ends: Option<Instant>,
    buzzed: bool,
}

impl World {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            rng: 0x9E37_79B9_7F4A_7C15,
            angle: 27.0,
            side: 0.0,
            target: 27.0,
            walk: true,
            next_switch: now + Duration::from_secs(8),
            upright: 25.0,
            calibrated: true,
            calibrating_until: None,
            charging: false,
            worn: true,
            phone_holds: false,
            second: false,
            fail_writes: false,
            battery: 80,
            vibration: true,
            delay: 15,
            link: None,
            unavailable_until: None,
            raw: RawPosture::Upright,
            slouch_since: None,
            buzz_ends: None,
            buzzed: false,
        }
    }

    fn random(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 40) as f32 / (1u64 << 24) as f32
    }

    fn threshold(&self) -> f32 {
        self.upright + 15.0
    }

    fn calibration(&self) -> CalibrationState {
        if self.calibrating_until.is_some() {
            CalibrationState::Calibrating
        } else if self.calibrated && !self.charging {
            CalibrationState::Calibrated { upright: self.upright, threshold: self.threshold(), lower: self.upright - 18.0 }
        } else {
            CalibrationState::NotCalibrated
        }
    }

    fn emit(&mut self, ev: DeviceEvent) {
        if let Some(tx) = &self.link {
            if tx.send(ev).is_err() {
                self.link = None;
            }
        }
    }

    fn available(&self, now: Instant) -> bool {
        !self.phone_holds && self.link.is_none() && self.unavailable_until.is_none_or(|t| now >= t)
    }

    fn step(&mut self, now: Instant) {
        let dt = 1.0 / HZ as f32;
        if let Some(t) = self.calibrating_until {
            if now >= t {
                self.calibrating_until = None;
                self.calibrated = true;
                self.upright = self.angle;
                self.target = self.angle;
                let c = self.calibration();
                self.emit(DeviceEvent::Calibration(c));
            }
        }
        if self.charging && self.battery < 100 && self.random() < dt / 20.0 {
            self.battery = (self.battery + 10).min(100);
            let b = self.battery;
            self.emit(DeviceEvent::Battery(Battery::Percent(b)));
        }

        if !self.worn {
            self.angle += (88.0 - self.angle) * 0.1;
        } else {
            if self.walk && now >= self.next_switch {
                let slouch = self.random() < 0.35;
                self.target = if slouch { self.threshold() + 3.0 + self.random() * 10.0 } else { self.upright - 2.0 + self.random() * 8.0 };
                self.next_switch = now + Duration::from_secs_f32(6.0 + self.random() * 9.0);
            }
            let noise = (self.random() - 0.5) * 0.5;
            self.angle += (self.target - self.angle) * 0.04 + noise;
        }
        self.side += ((self.random() - 0.5) * 0.4 - self.side * 0.05).clamp(-1.0, 1.0);

        let angle = if self.calibrating_until.is_some() {
            [self.random() * 180.0, self.random() * 10.0 - 5.0, self.random() * 360.0 - 180.0]
        } else {
            [self.angle, self.side, self.side * 0.5]
        };
        self.emit(DeviceEvent::Angle(angle));

        // The firmware's own Posture verdict and buzz.
        let slouching = self.calibrated && !self.charging && self.calibrating_until.is_none() && self.angle > self.threshold();
        let raw = if !slouching {
            self.slouch_since = None;
            self.buzzed = false;
            self.buzz_ends = None;
            RawPosture::Upright
        } else {
            let since = *self.slouch_since.get_or_insert(now);
            if self.buzz_ends.is_some_and(|t| now >= t) {
                self.buzz_ends = None;
            }
            if self.vibration && !self.buzzed && now.duration_since(since) >= Duration::from_secs(self.delay.into()) {
                self.buzzed = true;
                self.buzz_ends = Some(now + Duration::from_millis(900));
            }
            if self.buzz_ends.is_some() { RawPosture::Buzzing } else { RawPosture::Slouching }
        };
        if raw != self.raw {
            self.raw = raw;
            self.emit(DeviceEvent::Posture(raw));
        }
    }

    fn current_state(&self) -> Vec<DeviceEvent> {
        vec![
            DeviceEvent::Calibration(self.calibration()),
            DeviceEvent::Charging(self.charging),
            DeviceEvent::Battery(Battery::Percent(self.battery)),
            DeviceEvent::Vibration(self.vibration),
            DeviceEvent::Delay(self.delay),
            DeviceEvent::Posture(self.raw),
            DeviceEvent::Angle([self.angle, self.side, self.side * 0.5]),
        ]
    }
}

/// The simulated Device. Cheap to clone; all clones share one world.
#[derive(Clone)]
pub struct SimDevice {
    world: Arc<Mutex<World>>,
    started: Arc<Once>,
}

impl Default for SimDevice {
    fn default() -> Self {
        Self::new()
    }
}

impl SimDevice {
    pub fn new() -> Self {
        Self { world: Arc::new(Mutex::new(World::new())), started: Arc::new(Once::new()) }
    }

    /// Start the firmware loop. Needs a Tokio runtime; called on first use.
    fn ensure_running(&self) {
        let world = self.world.clone();
        self.started.call_once(move || {
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(Duration::from_micros(1_000_000 / HZ));
                tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                loop {
                    tick.tick().await;
                    world.lock().unwrap().step(Instant::now());
                }
            });
        });
    }

    pub fn control(&self, c: SimControl) {
        let mut w = self.world.lock().unwrap();
        let now = Instant::now();
        match c {
            SimControl::Sit => {
                w.walk = false;
                w.worn = true;
                w.target = w.upright + 1.0;
            }
            SimControl::Slouch => {
                w.walk = false;
                w.worn = true;
                w.target = w.threshold() + 8.0;
            }
            SimControl::Walk(on) => {
                w.walk = on;
                w.next_switch = now;
            }
            SimControl::Lean(deg) => {
                w.walk = false;
                w.worn = true;
                w.target = w.upright + deg;
            }
            SimControl::Charger(on) if on != w.charging => {
                w.charging = on;
                w.emit(DeviceEvent::Charging(on));
                let c = w.calibration();
                w.emit(DeviceEvent::Calibration(c));
            }
            SimControl::Charger(_) => {}
            SimControl::Drop => {
                w.emit(DeviceEvent::Disconnected);
                w.link = None;
                w.unavailable_until = Some(now + Duration::from_secs(3));
            }
            SimControl::PhoneHolds(on) => w.phone_holds = on,
            SimControl::Worn(on) => w.worn = on,
            SimControl::Battery(b) => {
                w.battery = b.min(100) / 10 * 10;
                let b = w.battery;
                w.emit(DeviceEvent::Battery(Battery::Percent(b)));
            }
            SimControl::SecondDevice(on) => w.second = on,
            SimControl::FailWrites(on) => w.fail_writes = on,
        }
    }

    pub fn status(&self) -> SimStatus {
        let w = self.world.lock().unwrap();
        SimStatus {
            angle: w.angle,
            upright: w.upright,
            threshold: w.threshold(),
            walk: w.walk,
            charging: w.charging,
            worn: w.worn,
            phone_holds: w.phone_holds,
            second_device: w.second,
            fail_writes: w.fail_writes,
            battery: w.battery,
            posture: match w.raw {
                RawPosture::Upright => "upright",
                RawPosture::Slouching => "slouching",
                RawPosture::Buzzing => "buzzing",
            },
            calibration: match w.calibration() {
                CalibrationState::NotCalibrated => "notCalibrated",
                CalibrationState::Calibrating => "calibrating",
                CalibrationState::Calibrated { .. } => "calibrated",
            },
            vibration: w.vibration,
            delay: w.delay,
            advertising: w.available(Instant::now()),
            connected: w.link.is_some(),
        }
    }
}

#[async_trait]
impl Device for SimDevice {
    async fn scan(&self) -> anyhow::Result<BoxStream<'static, Advert>> {
        self.ensure_running();
        let world = self.world.clone();
        let s = stream::unfold(world, |world| async move {
            tokio::time::sleep(Duration::from_millis(400)).await;
            let adverts = {
                let w = world.lock().unwrap();
                let mut a = vec![];
                if w.available(Instant::now()) {
                    a.push(Advert { id: DeviceId(MAIN_ID.into()), name: "UprightGO2 (simulated)".into(), rssi: Some(-58) });
                }
                if w.second {
                    a.push(Advert { id: DeviceId(SECOND_ID.into()), name: "UprightGO2 (second)".into(), rssi: Some(-84) });
                }
                a
            };
            Some((stream::iter(adverts), world))
        })
        .flatten();
        Ok(s.boxed())
    }

    async fn connect(&self, id: &DeviceId) -> anyhow::Result<Box<dyn Link>> {
        self.ensure_running();
        tokio::time::sleep(Duration::from_millis(1800)).await;
        let (tx, rx) = mpsc::unbounded_channel();
        {
            let mut w = self.world.lock().unwrap();
            if id.0 != MAIN_ID && id.0 != SECOND_ID {
                anyhow::bail!("unknown simulated device {id}");
            }
            if !w.available(Instant::now()) && w.link.is_none() {
                anyhow::bail!("the simulated GO 2 is not available");
            }
            w.link = Some(tx.clone());
            for ev in w.current_state() {
                let _ = tx.send(ev);
            }
        }
        Ok(Box::new(SimLink { world: self.world.clone(), rx: Some(rx), tx }))
    }
}

struct SimLink {
    world: Arc<Mutex<World>>,
    rx: Option<mpsc::UnboundedReceiver<DeviceEvent>>,
    tx: mpsc::UnboundedSender<DeviceEvent>,
}

impl SimLink {
    fn is_current(&self, w: &World) -> bool {
        w.link.as_ref().is_some_and(|l| l.same_channel(&self.tx))
    }
}

#[async_trait]
impl Link for SimLink {
    fn events(&mut self) -> BoxStream<'static, DeviceEvent> {
        match self.rx.take() {
            Some(rx) => tokio_stream_from(rx),
            None => stream::empty().boxed(),
        }
    }

    async fn send(&self, command: DeviceCommand) -> anyhow::Result<()> {
        tokio::time::sleep(Duration::from_millis(40)).await;
        let mut w = self.world.lock().unwrap();
        if !self.is_current(&w) {
            anyhow::bail!("not connected");
        }
        if w.fail_writes {
            anyhow::bail!("the simulated GO 2 refused the write");
        }
        match command {
            DeviceCommand::Calibrate => {
                if w.charging {
                    anyhow::bail!("on the charger");
                }
                w.emit(DeviceEvent::Calibration(CalibrationState::NotCalibrated));
                w.calibrating_until = Some(Instant::now() + Duration::from_millis(1700));
                w.emit(DeviceEvent::Calibration(CalibrationState::Calibrating));
            }
            DeviceCommand::SetVibration(on) => {
                w.vibration = on;
                w.emit(DeviceEvent::Vibration(on));
            }
            DeviceCommand::SetDelay(s) => w.delay = s,
        }
        Ok(())
    }

    async fn disconnect(&self) -> anyhow::Result<()> {
        let mut w = self.world.lock().unwrap();
        if self.is_current(&w) {
            w.link = None;
            // A released GO 2 is free for other clients about 4 s later.
            w.unavailable_until = Some(Instant::now() + Duration::from_secs(4));
        }
        Ok(())
    }
}

fn tokio_stream_from(mut rx: mpsc::UnboundedReceiver<DeviceEvent>) -> BoxStream<'static, DeviceEvent> {
    stream::poll_fn(move |cx| rx.poll_recv(cx)).boxed()
}
