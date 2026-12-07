//! The Device seam (spec §3): one interface for finding, connecting and disconnecting a GO 2, its
//! event stream, and the commands we send it. Implemented by the real Device over Bluetooth
//! ([`crate::gatt`], with the app's btleplug radio), the simulated Device ([`crate::sim`]) and the replay Device ([`crate::replay`]).

use std::fmt;

use async_trait::async_trait;
use futures::stream::BoxStream;
use serde::{Deserialize, Serialize};

/// Identifies one Device across runs: btleplug's `PeripheralId` rendered as a string (the Bluetooth
/// address on Windows). The GO 2 serial is unprogrammed, so it can't be used.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DeviceId(pub String);

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A GO 2 seen advertising. A connected Device does not advertise.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Advert {
    pub id: DeviceId,
    pub name: String,
    pub rssi: Option<i16>,
}

/// What `bac3` says, before any debouncing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RawPosture {
    Upright,
    Slouching,
    /// Slouching for longer than the Vibration delay: the Device is buzzing.
    Buzzing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CalibrationState {
    /// `00`: not calibrated, or on the charger.
    NotCalibrated,
    /// `01`: calibration in progress (~1.7 s).
    Calibrating,
    /// `02`: angles in degrees. `threshold` = upright + 15°, `lower` = upright − 18°.
    Calibrated { upright: f32, threshold: f32, lower: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Battery {
    Unknown,
    Percent(u8),
}

/// Everything the Device tells us. After a Connection is made, the stream starts with the current
/// Calibration state, charging, battery, Vibration, delay, Posture and Posture angle, then carries
/// notifications.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DeviceEvent {
    Posture(RawPosture),
    /// Forward tilt, sideways, twist — degrees.
    Angle([f32; 3]),
    Calibration(CalibrationState),
    Battery(Battery),
    /// On the charger (charging or full but docked).
    Charging(bool),
    Vibration(bool),
    /// Vibration delay in seconds.
    Delay(u16),
    /// The link dropped without us asking.
    Disconnected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceCommand {
    Calibrate,
    SetVibration(bool),
    /// Seconds; one of [`crate::protocol::DELAY_CHOICES`].
    SetDelay(u16),
}

/// Finds and connects to GO 2 Devices.
#[async_trait]
pub trait Device: Send + Sync + 'static {
    /// Advertisements from GO 2 Devices in range, until the stream is dropped.
    async fn scan(&self) -> anyhow::Result<BoxStream<'static, Advert>>;

    /// Connect, discover, subscribe and read the current state. Every GATT operation is bounded.
    async fn connect(&self, id: &DeviceId) -> anyhow::Result<Box<dyn Link>>;
}

/// One live Connection to a Device.
#[async_trait]
pub trait Link: Send + Sync {
    /// The event stream. Can be taken once.
    fn events(&mut self) -> BoxStream<'static, DeviceEvent>;

    async fn send(&self, command: DeviceCommand) -> anyhow::Result<()>;

    /// Release the Device so another client (the phone app) can take it.
    async fn disconnect(&self) -> anyhow::Result<()>;
}
