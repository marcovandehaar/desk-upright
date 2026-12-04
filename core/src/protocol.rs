//! The subset of the Upright GO 2 BLE protocol Desk Upright uses (spec §4).
//!
//! Pure decoding and encoding: no Bluetooth here. Every characteristic is a 16-bit UUID on the
//! Bluetooth base UUID; multi-byte values are little-endian; angles are int16 tenths of a degree.

use crate::device::{Battery, CalibrationState, RawPosture};

pub const POSTURE: u16 = 0xbac3;
pub const ANGLE: u16 = 0xbac4;
pub const CALIBRATE: u16 = 0xbac1;
pub const CALIBRATION_STATE: u16 = 0xbac2;
pub const VIBRATION: u16 = 0xbab5;
pub const DELAY_BLOCK: u16 = 0xbab2;
pub const BATTERY: u16 = 0xbad1;
pub const CHARGING: u16 = 0xbad2;
pub const GENERAL_SETTINGS: u16 = 0xbab3;

/// Characteristics that must be present after discovery, or the Connection is retried once.
pub const REQUIRED: [u16; 5] = [CALIBRATION_STATE, POSTURE, ANGLE, BATTERY, CHARGING];

/// Delays the Desktop client offers, in seconds.
pub const DELAY_CHOICES: [u16; 4] = [5, 15, 30, 60];

/// The full 128-bit UUID string for a 16-bit GO 2 characteristic.
pub fn uuid_string(short: u16) -> String {
    format!("0000{short:04x}-0000-1000-8000-00805f9b34fb")
}

/// A GO 2 advertises as `UprightGO2…` (or `UprightGOS…`); its firmware-update mode (`…DFU`) is skipped.
pub fn is_go2_name(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    (l.starts_with("uprightgo2") || l.starts_with("uprightgos")) && !l.contains("dfu")
}

fn i16_at(v: &[u8], at: usize) -> Option<i16> {
    Some(i16::from_le_bytes([*v.get(at)?, *v.get(at + 1)?]))
}

fn tenths(v: i16) -> f32 {
    v as f32 / 10.0
}

/// `bac3`: byte 0 is `0` Upright, `1` Slouching, `2` buzzing (still Slouching). Other values are unknown.
pub fn decode_posture(v: &[u8]) -> Option<RawPosture> {
    match v.first()? {
        0 => Some(RawPosture::Upright),
        1 => Some(RawPosture::Slouching),
        2 => Some(RawPosture::Buzzing),
        _ => None,
    }
}

/// `bac4`: three int16 angles. `[0]` is the absolute forward tilt Posture is judged on.
pub fn decode_angle(v: &[u8]) -> Option<[f32; 3]> {
    Some([tenths(i16_at(v, 0)?), tenths(i16_at(v, 2)?), tenths(i16_at(v, 4)?)])
}

/// `bac2`: `00` not calibrated (also while charging), `01` calibrating, `02` calibrated with the
/// upright angle at 1, the Slouching threshold at 3 and the lower bound at 5.
pub fn decode_calibration(v: &[u8]) -> Option<CalibrationState> {
    match v.first()? {
        0 => Some(CalibrationState::NotCalibrated),
        1 => Some(CalibrationState::Calibrating),
        2 => Some(CalibrationState::Calibrated {
            upright: tenths(i16_at(v, 1)?),
            threshold: tenths(i16_at(v, 3)?),
            lower: tenths(i16_at(v, 5)?),
        }),
        _ => None,
    }
}

/// `bad1`: byte 0 is an index: `0` unknown, `1` 0 %, `n` → (n − 2) × 10 %.
pub fn decode_battery(v: &[u8]) -> Option<Battery> {
    match *v.first()? {
        0 => Some(Battery::Unknown),
        n => Some(Battery::Percent(((n.saturating_sub(2)) as u16 * 10).min(100) as u8)),
    }
}

/// `bad2`: byte 0 is `0` off the charger, `1` charging, `2` full but docked. Both 1 and 2 are on the charger.
pub fn decode_charging(v: &[u8]) -> Option<bool> {
    Some(*v.first()? != 0)
}

/// `bab5`: `[m, m]` with `m = 0` On, `1` Off.
pub fn decode_vibration(v: &[u8]) -> Option<bool> {
    Some(*v.first()? == 0)
}

pub fn encode_vibration(on: bool) -> [u8; 2] {
    let m = if on { 0 } else { 1 };
    [m, m]
}

/// `bab2`: a 15-byte block; bytes 1–2 are the Vibration delay as uint16 seconds × 10.
pub fn decode_delay(block: &[u8]) -> Option<u16> {
    if block.len() < 15 {
        return None;
    }
    Some(u16::from_le_bytes([block[1], block[2]]) / 10)
}

/// The `bab2` block with only the delay changed: read it, change bytes 1–2, write all 15 back.
pub fn encode_delay(block: &[u8], seconds: u16) -> Option<Vec<u8>> {
    if block.len() < 15 {
        return None;
    }
    let mut out = block[..15].to_vec();
    out[1..3].copy_from_slice(&(seconds * 10).to_le_bytes());
    Some(out)
}

/// Write `[0x00]` to `bac1` to calibrate.
pub const CALIBRATE_PAYLOAD: [u8; 1] = [0x00];

/// Decode a notification or read from one of the characteristics we use into Device events.
pub fn decode(short_uuid: u16, value: &[u8]) -> Option<crate::device::DeviceEvent> {
    use crate::device::DeviceEvent as E;
    match short_uuid {
        POSTURE => decode_posture(value).map(E::Posture),
        ANGLE => decode_angle(value).map(E::Angle),
        CALIBRATION_STATE => decode_calibration(value).map(E::Calibration),
        BATTERY => decode_battery(value).map(E::Battery),
        CHARGING => decode_charging(value).map(E::Charging),
        VIBRATION => decode_vibration(value).map(E::Vibration),
        DELAY_BLOCK => decode_delay(value).map(E::Delay),
        _ => None,
    }
}
