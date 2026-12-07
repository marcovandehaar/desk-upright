//! The real Device (spec §4) over a Bluetooth LE radio: finding GO 2s, connecting, the initial
//! state, notifications, commands, and a deadline on every GATT operation.
//!
//! The radio itself sits behind [`Radio`] and [`Peripheral`]: the app implements them with btleplug,
//! tests with a fake. Everything the GO 2 needs beyond plain GATT reads and writes lives here.

use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, bail, Context};
use async_trait::async_trait;
use futures::future::{BoxFuture, FutureExt};
use futures::stream::{self, BoxStream, StreamExt};

use crate::device::{Advert, Device, DeviceCommand, DeviceEvent, DeviceId, Link};
use crate::protocol::{self, *};

/// Every GATT operation gets this long before it counts as failed (spec §4).
pub const GATT_DEADLINE: Duration = Duration::from_secs(10);

/// Subscribed to when present, so every change arrives as a notification.
const SUBSCRIBED: [u16; 6] = [POSTURE, ANGLE, CALIBRATION_STATE, BATTERY, CHARGING, VIBRATION];

/// Read once on connecting, in this order: what the Device is (calibrated, on the charger) before
/// what it measures, so Posture is never judged against a stale state.
const READ_ON_CONNECT: [u16; 7] = [CALIBRATION_STATE, CHARGING, BATTERY, VIBRATION, DELAY_BLOCK, POSTURE, ANGLE];

/// A Bluetooth LE radio.
#[async_trait]
pub trait Radio: Send + Sync + 'static {
    type Peripheral: Peripheral;

    /// Every advertisement heard, from any device, until the stream is dropped; the scan stops
    /// then. `name` is empty when the advertisement carries none.
    async fn scan(&self) -> anyhow::Result<BoxStream<'static, Advert>>;

    /// The device with this id, as last heard by the radio.
    async fn peripheral(&self, id: &DeviceId) -> anyhow::Result<Self::Peripheral>;
}

/// One device's GATT, by 16-bit characteristic UUID (see [`crate::protocol`]).
#[async_trait]
pub trait Peripheral: Send + Sync + 'static {
    async fn connect(&self) -> anyhow::Result<()>;

    /// Discover services; the characteristics present.
    async fn discover(&self) -> anyhow::Result<Vec<u16>>;

    /// Notifications from subscribed characteristics, from now on.
    async fn notifications(&self) -> anyhow::Result<BoxStream<'static, (u16, Vec<u8>)>>;

    async fn subscribe(&self, characteristic: u16) -> anyhow::Result<()>;

    async fn read(&self, characteristic: u16) -> anyhow::Result<Vec<u8>>;

    /// Write with response.
    async fn write(&self, characteristic: u16, value: &[u8]) -> anyhow::Result<()>;

    /// Resolves when the radio reports the link to this device down.
    async fn disconnected(&self) -> anyhow::Result<BoxFuture<'static, ()>>;

    async fn disconnect(&self) -> anyhow::Result<()>;
}

/// The GO 2 over a [`Radio`].
pub struct GattDevice<R> {
    radio: R,
}

impl<R: Radio> GattDevice<R> {
    pub fn new(radio: R) -> Self {
        Self { radio }
    }
}

#[async_trait]
impl<R: Radio> Device for GattDevice<R> {
    async fn scan(&self) -> anyhow::Result<BoxStream<'static, Advert>> {
        let heard = self.radio.scan().await?;
        Ok(heard.filter(|a| std::future::ready(protocol::is_go2_name(&a.name))).boxed())
    }

    async fn connect(&self, id: &DeviceId) -> anyhow::Result<Box<dyn Link>> {
        let p = Arc::new(within(self.radio.peripheral(id)).await.context("finding the Device")?);
        // Half-connected, the GO 2 would refuse the phone app: a connect that fails or is
        // cancelled releases it.
        let mut release = Release(Some(p.clone()));
        let opened = open(&*p).await;
        if opened.is_err() {
            let _ = within(p.disconnect()).await;
        }
        release.0 = None;
        let events = opened?;
        Ok(Box::new(GattLink { peripheral: p, events: Mutex::new(Some(events)) }))
    }
}

/// Disconnects the peripheral it holds when dropped: a cancelled connect still releases the GO 2.
struct Release<P: Peripheral>(Option<Arc<P>>);

impl<P: Peripheral> Drop for Release<P> {
    fn drop(&mut self) {
        if let (Some(p), Ok(runtime)) = (self.0.take(), tokio::runtime::Handle::try_current()) {
            runtime.spawn(async move { within(p.disconnect()).await });
        }
    }
}

/// Bound a GATT operation by [`GATT_DEADLINE`].
async fn within<T>(op: impl Future<Output = anyhow::Result<T>>) -> anyhow::Result<T> {
    tokio::time::timeout(GATT_DEADLINE, op).await.map_err(|_| anyhow!("no answer in {GATT_DEADLINE:?}"))?
}

/// Connect, discover, subscribe and read the initial state; the Device's events from then on.
async fn open<P: Peripheral>(p: &P) -> anyhow::Result<BoxStream<'static, DeviceEvent>> {
    let present = connect_retrying_incomplete(p).await?;

    // Listen before subscribing, so nothing sent in between is lost.
    let mut notified = within(p.notifications()).await.context("listening")?;
    let down = within(p.disconnected()).await.context("watching the link")?;
    for c in SUBSCRIBED.into_iter().filter(|c| present.contains(c)) {
        within(p.subscribe(c)).await.with_context(|| format!("subscribing to {c:04x}"))?;
    }

    // A notification already here before a characteristic's read starts is in that read: drop
    // it, or the Device would seem to go back in time. Any later one might be newer than the read
    // (replies and notifications travel separately), so keep it: at worst a value is told twice.
    let mut initial = vec![];
    let mut since = vec![];
    for c in READ_ON_CONNECT.into_iter().filter(|c| present.contains(c)) {
        while let Some(Some(n)) = notified.next().now_or_never() {
            since.push(n);
        }
        since.retain(|(k, _)| *k != c);
        let value = within(p.read(c)).await.with_context(|| format!("reading {c:04x}"))?;
        initial.extend(protocol::decode(c, &value));
    }

    let changes = stream::iter(since)
        .chain(notified)
        .filter_map(|(c, v)| std::future::ready(protocol::decode(c, &v)));
    Ok(stream::iter(initial)
        .chain(changes)
        .take_until(down)
        .chain(stream::once(std::future::ready(DeviceEvent::Disconnected)))
        .boxed())
}

/// Connect and discover. A GO 2 missing a required characteristic is reconnected once (spec §4).
async fn connect_retrying_incomplete<P: Peripheral>(p: &P) -> anyhow::Result<Vec<u16>> {
    let mut retried = false;
    loop {
        within(p.connect()).await.context("connecting")?;
        let present = within(p.discover()).await.context("discovering")?;
        let missing: Vec<u16> = REQUIRED.into_iter().filter(|c| !present.contains(c)).collect();
        if missing.is_empty() {
            return Ok(present);
        }
        if retried {
            bail!("the Device has no {missing:04x?}");
        }
        let _ = within(p.disconnect()).await;
        retried = true;
    }
}

struct GattLink<P> {
    peripheral: Arc<P>,
    /// Behind a mutex only because a Link is shared between threads; taken once.
    events: Mutex<Option<BoxStream<'static, DeviceEvent>>>,
}

#[async_trait]
impl<P: Peripheral> Link for GattLink<P> {
    fn events(&mut self) -> BoxStream<'static, DeviceEvent> {
        self.events.get_mut().unwrap().take().unwrap_or_else(|| stream::empty().boxed())
    }

    async fn send(&self, command: DeviceCommand) -> anyhow::Result<()> {
        let p = &self.peripheral;
        match command {
            DeviceCommand::Calibrate => within(p.write(CALIBRATE, &CALIBRATE_PAYLOAD)).await,
            DeviceCommand::SetVibration(on) => within(p.write(VIBRATION, &encode_vibration(on))).await,
            DeviceCommand::SetDelay(seconds) => {
                let block = within(p.read(DELAY_BLOCK)).await?;
                let changed = encode_delay(&block, seconds)
                    .with_context(|| format!("the delay block is {} bytes, not 15", block.len()))?;
                within(p.write(DELAY_BLOCK, &changed)).await
            }
        }
    }

    async fn disconnect(&self) -> anyhow::Result<()> {
        within(self.peripheral.disconnect()).await
    }
}
