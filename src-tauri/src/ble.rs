//! The Bluetooth LE radio under the real Device: btleplug behind the core's [`Radio`] and
//! [`Peripheral`]. Plain GATT only; everything GO 2-specific (and every deadline) is in the core.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use anyhow::{anyhow, Context};
use async_trait::async_trait;
use btleplug::api::bleuuid::BleUuid;
use btleplug::api::{Central, CentralEvent, Characteristic, Manager as _, Peripheral as _, ScanFilter, WriteType};
use btleplug::platform::{Adapter, Manager, PeripheralId};
use desk_upright_core::device::{Advert, DeviceId};
use desk_upright_core::gatt::{Peripheral, Radio};
use futures::future::BoxFuture;
use futures::stream::{BoxStream, StreamExt};
use tokio::sync::OnceCell;

/// The PC's first Bluetooth adapter, found when first needed: without one, scanning fails and the
/// runtime keeps retrying, so turning Bluetooth on later just works.
#[derive(Clone, Default)]
pub struct Bluetooth {
    adapter: Arc<OnceCell<Adapter>>,
    /// Scans in progress. The radio scans while there is at least one.
    scans: Arc<tokio::sync::Mutex<usize>>,
}

impl Bluetooth {
    async fn adapter(&self) -> anyhow::Result<&Adapter> {
        self.adapter
            .get_or_try_init(|| async {
                let manager = Manager::new().await?;
                let adapters = manager.adapters().await?;
                adapters.into_iter().next().ok_or_else(|| anyhow!("no Bluetooth adapter"))
            })
            .await
    }
}

/// A Device id is the serialised btleplug peripheral id (spec §4), so it can be remembered. On
/// Windows that is the Bluetooth address, kept as plain text rather than a JSON string.
fn device_id(id: &PeripheralId) -> DeviceId {
    match serde_json::to_value(id).expect("a peripheral id serialises") {
        serde_json::Value::String(text) => DeviceId(text),
        other => DeviceId(other.to_string()),
    }
}

fn peripheral_id(id: &DeviceId) -> anyhow::Result<PeripheralId> {
    serde_json::from_str(&id.0)
        .or_else(|_| serde_json::from_value(serde_json::Value::String(id.0.clone())))
        .with_context(|| format!("not a Bluetooth device id: {}", id.0))
}

/// Stops the radio scanning when the last scan stream is dropped.
struct ScanGuard(Bluetooth);

impl Drop for ScanGuard {
    fn drop(&mut self) {
        let bt = self.0.clone();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                let mut scans = bt.scans.lock().await;
                *scans -= 1;
                if *scans == 0 {
                    if let Ok(adapter) = bt.adapter().await {
                        let _ = adapter.stop_scan().await;
                    }
                }
            });
        }
    }
}

#[async_trait]
impl Radio for Bluetooth {
    type Peripheral = BlePeripheral;

    async fn scan(&self) -> anyhow::Result<BoxStream<'static, Advert>> {
        let adapter = self.adapter().await?.clone();
        let events = adapter.events().await?;
        {
            let mut scans = self.scans.lock().await;
            if *scans == 0 {
                adapter.start_scan(ScanFilter::default()).await?;
            }
            *scans += 1;
        }
        let guard = ScanGuard(self.clone());
        let heard = events.filter_map(move |event| {
            let adapter = adapter.clone();
            let _ = &guard;
            async move {
                let (CentralEvent::DeviceDiscovered(id) | CentralEvent::DeviceUpdated(id)) = event else {
                    return None;
                };
                let props = adapter.peripheral(&id).await.ok()?.properties().await.ok()??;
                Some(Advert { id: device_id(&id), name: props.local_name.unwrap_or_default(), rssi: props.rssi })
            }
        });
        Ok(heard.boxed())
    }

    async fn peripheral(&self, id: &DeviceId) -> anyhow::Result<BlePeripheral> {
        let adapter = self.adapter().await?.clone();
        let peripheral = adapter.peripheral(&peripheral_id(id)?).await?;
        Ok(BlePeripheral { adapter, peripheral, characteristics: Mutex::default() })
    }
}

pub struct BlePeripheral {
    adapter: Adapter,
    peripheral: btleplug::platform::Peripheral,
    /// By 16-bit UUID, from the last discovery.
    characteristics: Mutex<HashMap<u16, Characteristic>>,
}

impl BlePeripheral {
    fn characteristic(&self, short: u16) -> anyhow::Result<Characteristic> {
        let found = self.characteristics.lock().unwrap().get(&short).cloned();
        found.ok_or_else(|| anyhow!("no characteristic {short:04x}"))
    }
}

#[async_trait]
impl Peripheral for BlePeripheral {
    async fn connect(&self) -> anyhow::Result<()> {
        Ok(self.peripheral.connect().await?)
    }

    async fn discover(&self) -> anyhow::Result<Vec<u16>> {
        self.peripheral.discover_services().await?;
        let found: HashMap<u16, Characteristic> = self
            .peripheral
            .characteristics()
            .into_iter()
            .filter_map(|c| Some((c.uuid.to_ble_u16()?, c)))
            .collect();
        let present = found.keys().copied().collect();
        *self.characteristics.lock().unwrap() = found;
        Ok(present)
    }

    async fn notifications(&self) -> anyhow::Result<BoxStream<'static, (u16, Vec<u8>)>> {
        let notified = self.peripheral.notifications().await?;
        Ok(notified.filter_map(|n| async move { Some((n.uuid.to_ble_u16()?, n.value)) }).boxed())
    }

    async fn subscribe(&self, characteristic: u16) -> anyhow::Result<()> {
        Ok(self.peripheral.subscribe(&self.characteristic(characteristic)?).await?)
    }

    async fn read(&self, characteristic: u16) -> anyhow::Result<Vec<u8>> {
        Ok(self.peripheral.read(&self.characteristic(characteristic)?).await?)
    }

    async fn write(&self, characteristic: u16, value: &[u8]) -> anyhow::Result<()> {
        let c = self.characteristic(characteristic)?;
        Ok(self.peripheral.write(&c, value, WriteType::WithResponse).await?)
    }

    async fn disconnected(&self) -> anyhow::Result<BoxFuture<'static, ()>> {
        let id = self.peripheral.id();
        let mut events = self.adapter.events().await?;
        Ok(Box::pin(async move {
            while let Some(event) = events.next().await {
                if matches!(event, CentralEvent::DeviceDisconnected(ref d) if *d == id) {
                    return;
                }
            }
        }))
    }

    async fn disconnect(&self) -> anyhow::Result<()> {
        Ok(self.peripheral.disconnect().await?)
    }
}
