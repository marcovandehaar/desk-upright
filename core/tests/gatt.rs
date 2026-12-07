//! The real Device over a Bluetooth LE radio (spec §4), driven through a fake radio: what it finds,
//! how it connects, what it emits, how it sends commands, and its deadlines.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures::future::BoxFuture;
use futures::stream::{self, BoxStream, StreamExt};
use tokio::sync::{mpsc, watch};
use tokio::time::{Duration, Instant};

use desk_upright_core::device::{
    Advert, Battery, CalibrationState, Device, DeviceCommand, DeviceEvent, DeviceId, Link, RawPosture,
};
use desk_upright_core::gatt::{GattDevice, Peripheral, Radio};

/// What the fake radio and its one peripheral do, and what was asked of them.
#[derive(Default)]
struct World {
    adverts: Vec<Advert>,
    scanning: bool,
    /// Characteristics found by each successive discovery; the last one repeats.
    discoveries: Vec<Vec<u16>>,
    values: HashMap<u16, Vec<u8>>,
    /// Changes the GO 2 makes right after a call, e.g. after `"subscribe bac3"`.
    changes_after: HashMap<String, Vec<(u16, Vec<u8>)>>,
    listeners: Vec<mpsc::UnboundedSender<(u16, Vec<u8>)>>,
    /// Operations that never answer: "connect", "read", "write", ...
    hang: HashSet<&'static str>,
    calls: Vec<String>,
}

#[derive(Clone, Default)]
struct Fake {
    world: Arc<Mutex<World>>,
    down: Arc<watch::Sender<bool>>,
}

impl Fake {
    fn new() -> Self {
        let fake = Self::default();
        {
            let mut w = fake.world.lock().unwrap();
            w.discoveries = vec![vec![0xbac1, 0xbac2, 0xbac3, 0xbac4, 0xbad1, 0xbad2, 0xbab5, 0xbab2]];
        }
        fake
    }

    fn with(self, f: impl FnOnce(&mut World)) -> Self {
        f(&mut self.world.lock().unwrap());
        self
    }

    /// A worn, calibrated GO 2 at 80 %, off the charger, Vibration on with a 15 s delay.
    fn go2() -> Self {
        Self::new().with(|w| {
            w.values = HashMap::from([
                (0xbac2, vec![2, 0x64, 0, 0x96, 0, 0x32, 0]),
                (0xbad2, vec![0]),
                (0xbad1, vec![10]),
                (0xbab5, vec![0, 0]),
                (0xbab2, delay_block(15)),
                (0xbac3, vec![0]),
                (0xbac4, vec![0x6e, 0, 0, 0, 0, 0]),
            ]);
        })
    }

    /// The GO 2's value changes, and it notifies.
    fn change(&self, c: u16, value: &[u8]) {
        change(&mut self.world.lock().unwrap(), c, value.to_vec());
    }

    fn calls(&self) -> Vec<String> {
        self.world.lock().unwrap().calls.clone()
    }

    fn device(&self) -> GattDevice<Fake> {
        GattDevice::new(self.clone())
    }

    async fn step(&self, op: &'static str, call: String) {
        let hangs = {
            let mut w = self.world.lock().unwrap();
            w.calls.push(call.clone());
            w.hang.contains(op)
        };
        if hangs {
            std::future::pending::<()>().await;
        }
        let mut w = self.world.lock().unwrap();
        for (c, v) in w.changes_after.remove(&call).unwrap_or_default() {
            change(&mut w, c, v);
        }
    }
}

fn change(w: &mut World, c: u16, value: Vec<u8>) {
    w.values.insert(c, value.clone());
    for l in &w.listeners {
        let _ = l.send((c, value.clone()));
    }
}

/// The scan stream marks the scan stopped when it is dropped.
struct ScanGuard(Arc<Mutex<World>>);
impl Drop for ScanGuard {
    fn drop(&mut self) {
        self.0.lock().unwrap().scanning = false;
    }
}

#[async_trait]
impl Radio for Fake {
    type Peripheral = Fake;

    async fn scan(&self) -> anyhow::Result<BoxStream<'static, Advert>> {
        let adverts = {
            let mut w = self.world.lock().unwrap();
            w.scanning = true;
            w.adverts.clone()
        };
        let guard = ScanGuard(self.world.clone());
        Ok(stream::iter(adverts).chain(stream::pending()).map(move |a| (&guard, a).1).boxed())
    }

    async fn peripheral(&self, _id: &DeviceId) -> anyhow::Result<Fake> {
        Ok(self.clone())
    }
}

#[async_trait]
impl Peripheral for Fake {
    async fn connect(&self) -> anyhow::Result<()> {
        self.step("connect", "connect".into()).await;
        Ok(())
    }

    async fn discover(&self) -> anyhow::Result<Vec<u16>> {
        self.step("discover", "discover".into()).await;
        let mut w = self.world.lock().unwrap();
        let found = w.discoveries[0].clone();
        if w.discoveries.len() > 1 {
            w.discoveries.remove(0);
        }
        Ok(found)
    }

    async fn notifications(&self) -> anyhow::Result<BoxStream<'static, (u16, Vec<u8>)>> {
        self.step("notifications", "notifications".into()).await;
        let (tx, mut rx) = mpsc::unbounded_channel();
        self.world.lock().unwrap().listeners.push(tx);
        Ok(stream::poll_fn(move |cx| rx.poll_recv(cx)).boxed())
    }

    async fn subscribe(&self, c: u16) -> anyhow::Result<()> {
        self.step("subscribe", format!("subscribe {c:04x}")).await;
        Ok(())
    }

    /// The value as the read finds it; changes after it are notified after the reply.
    async fn read(&self, c: u16) -> anyhow::Result<Vec<u8>> {
        let value = self.world.lock().unwrap().values.get(&c).cloned();
        self.step("read", format!("read {c:04x}")).await;
        value.ok_or_else(|| anyhow::anyhow!("no {c:04x}"))
    }

    async fn write(&self, c: u16, value: &[u8]) -> anyhow::Result<()> {
        self.step("write", format!("write {c:04x} {value:02x?}")).await;
        self.world.lock().unwrap().values.insert(c, value.to_vec());
        Ok(())
    }

    async fn disconnected(&self) -> anyhow::Result<BoxFuture<'static, ()>> {
        let mut down = self.down.subscribe();
        Ok(Box::pin(async move {
            let _ = down.wait_for(|d| *d).await;
        }))
    }

    async fn disconnect(&self) -> anyhow::Result<()> {
        self.step("disconnect", "disconnect".into()).await;
        Ok(())
    }
}

/// A `bab2` block with this delay and recognisable bytes around it.
fn delay_block(seconds: u16) -> Vec<u8> {
    let mut b: Vec<u8> = (0xa0..0xaf).collect();
    b[1..3].copy_from_slice(&(seconds * 10).to_le_bytes());
    b
}

fn advert(name: &str) -> Advert {
    Advert { id: DeviceId(format!("id-{name}")), name: name.into(), rssi: Some(-60) }
}

#[tokio::test(start_paused = true)]
async fn scanning_finds_only_go2s_and_stops_when_dropped() {
    let fake = Fake::new().with(|w| {
        w.adverts = ["Headphones", "UprightGO2 4F2A", "", "UprightGO2 DFU", "UprightGOS 11", "uprightgo2 lower"].map(advert).to_vec();
    });
    let mut found = fake.device().scan().await.unwrap();
    let mut names = vec![];
    for _ in 0..3 {
        names.push(found.next().await.unwrap().name);
    }
    assert_eq!(names, ["UprightGO2 4F2A", "UprightGOS 11", "uprightgo2 lower"]);
    assert!(fake.world.lock().unwrap().scanning);
    drop(found);
    assert!(!fake.world.lock().unwrap().scanning);
}

#[tokio::test(start_paused = true)]
async fn connecting_tells_the_whole_state_before_any_change() {
    let fake = Fake::go2();
    let mut link = fake.device().connect(&DeviceId("go2".into())).await.unwrap();
    fake.change(0xbac3, &[1]);
    assert_eq!(
        link.events().take(8).collect::<Vec<_>>().await,
        [
            DeviceEvent::Calibration(CalibrationState::Calibrated { upright: 10.0, threshold: 15.0, lower: 5.0 }),
            DeviceEvent::Charging(false),
            DeviceEvent::Battery(Battery::Percent(80)),
            DeviceEvent::Vibration(true),
            DeviceEvent::Delay(15),
            DeviceEvent::Posture(RawPosture::Upright),
            DeviceEvent::Angle([11.0, 0.0, 0.0]),
            DeviceEvent::Posture(RawPosture::Slouching),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn changes_while_connecting_are_told_once_and_in_order() {
    let fake = Fake::go2().with(|w| {
        // Before Posture is read: superseded by the read.
        w.changes_after.insert("subscribe bac3".into(), vec![(0xbac3, vec![1])]);
        w.changes_after.insert("read bac2".into(), vec![(0xbac3, vec![0])]);
        // After Calibration is read: a change.
        w.changes_after.insert("read bad1".into(), vec![(0xbac2, vec![1])]);
    });
    let mut link = fake.device().connect(&DeviceId("go2".into())).await.unwrap();
    fake.change(0xbad2, &[1]);
    let events = link.events().take(9).collect::<Vec<_>>().await;
    assert_eq!(
        events[5..],
        [
            DeviceEvent::Posture(RawPosture::Upright),
            DeviceEvent::Angle([11.0, 0.0, 0.0]),
            DeviceEvent::Calibration(CalibrationState::Calibrating),
            DeviceEvent::Charging(true),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_go2_missing_characteristics_is_reconnected_once() {
    let all = vec![0xbac1, 0xbac2, 0xbac3, 0xbac4, 0xbad1, 0xbad2, 0xbab5, 0xbab2];
    let partial = vec![0xbac1, 0xbac2, 0xbac3, 0xbad1, 0xbad2];

    let fake = Fake::go2().with(|w| w.discoveries = vec![partial.clone(), all]);
    assert!(fake.device().connect(&DeviceId("go2".into())).await.is_ok());
    assert_eq!(fake.calls()[..5], ["connect", "discover", "disconnect", "connect", "discover"]);

    let fake = Fake::go2().with(|w| w.discoveries = vec![partial]);
    let failed = fake.device().connect(&DeviceId("go2".into())).await;
    assert!(failed.is_err());
    assert_eq!(fake.calls(), ["connect", "discover", "disconnect", "connect", "discover", "disconnect"]);
}

async fn connected(fake: &Fake) -> Box<dyn Link> {
    let link = fake.device().connect(&DeviceId("go2".into())).await.unwrap();
    fake.world.lock().unwrap().calls.clear();
    link
}

#[tokio::test(start_paused = true)]
async fn commands_write_the_go2() {
    let fake = Fake::go2();
    let link = connected(&fake).await;
    link.send(DeviceCommand::Calibrate).await.unwrap();
    link.send(DeviceCommand::SetVibration(false)).await.unwrap();
    link.send(DeviceCommand::SetVibration(true)).await.unwrap();
    assert_eq!(fake.calls(), ["write bac1 [00]", "write bab5 [01, 01]", "write bab5 [00, 00]"]);
}

#[tokio::test(start_paused = true)]
async fn a_delay_changes_only_the_delay_in_its_block() {
    let fake = Fake::go2();
    let link = connected(&fake).await;
    for seconds in [5, 30, 60, 15] {
        link.send(DeviceCommand::SetDelay(seconds)).await.unwrap();
        assert_eq!(fake.world.lock().unwrap().values[&0xbab2], delay_block(seconds));
    }
    assert_eq!(fake.calls()[..2], ["read bab2", "write bab2 [a0, 32, 00, a3, a4, a5, a6, a7, a8, a9, aa, ab, ac, ad, ae]"]);
}

#[tokio::test(start_paused = true)]
async fn a_hung_operation_fails_after_ten_seconds() {
    for op in ["connect", "discover", "notifications", "subscribe", "read"] {
        let fake = Fake::go2().with(|w| _ = w.hang.insert(op));
        let start = Instant::now();
        assert!(fake.device().connect(&DeviceId("go2".into())).await.is_err(), "{op}");
        assert_eq!(start.elapsed(), Duration::from_secs(10), "{op}");
        assert_eq!(fake.calls().last().unwrap(), "disconnect", "a connect hung in {op} releases the GO 2");
    }

    let fake = Fake::go2();
    let link = connected(&fake).await;
    fake.world.lock().unwrap().hang.insert("write");
    let start = Instant::now();
    assert!(link.send(DeviceCommand::Calibrate).await.is_err());
    assert!(link.send(DeviceCommand::SetDelay(30)).await.is_err());
    assert_eq!(start.elapsed(), Duration::from_secs(20));
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_connect_releases_the_go2() {
    let fake = Fake::go2().with(|w| _ = w.hang.insert("read"));
    let device = fake.device();
    let connecting = tokio::spawn(async move { device.connect(&DeviceId("go2".into())).await.map(drop) });
    tokio::time::sleep(Duration::from_secs(1)).await;
    connecting.abort();
    let _ = connecting.await;
    tokio::time::sleep(Duration::from_millis(1)).await;
    assert_eq!(fake.calls().last().unwrap(), "disconnect");
}

#[tokio::test(start_paused = true)]
async fn the_link_going_down_is_told_once_and_ends_the_events() {
    let fake = Fake::go2();
    let mut link = connected(&fake).await;
    let mut events = link.events();
    assert_eq!((&mut events).take(7).count().await, 7, "the initial state");
    fake.down.send_replace(true);
    assert_eq!(events.next().await, Some(DeviceEvent::Disconnected));
    assert_eq!(events.next().await, None);
}

#[tokio::test(start_paused = true)]
async fn disconnect_releases_the_go2() {
    let fake = Fake::go2();
    let link = connected(&fake).await;
    link.disconnect().await.unwrap();
    assert_eq!(fake.calls(), ["disconnect"]);
}
