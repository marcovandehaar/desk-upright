//! Replay Device (spec §3): turns a recorded probe log from a real GO 2 (the `ble-spike` probe on
//! branch `prototype/ble-spike`) into a timeline of Device events, decoded with [`crate::protocol`].
//!
//! The probe logs reads, notifications, posture changes, polled power state and the angle twice a
//! second. Lines it can't interpret are skipped.

use std::time::Duration;

use crate::device::DeviceEvent;
use crate::protocol;

/// One Device event at its time in the log.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timed {
    pub at: Duration,
    pub event: DeviceEvent,
}

/// Parse a probe log into a timeline, starting at its `connected` line.
pub fn parse(log: &str) -> Vec<Timed> {
    let mut out = Vec::new();
    let mut connected = false;
    for line in log.lines() {
        let Some((at, rest)) = split_time(line) else { continue };
        if rest == "connected" {
            connected = true;
            continue;
        }
        if !connected {
            continue;
        }
        for event in events(rest) {
            out.push(Timed { at, event });
        }
    }
    out
}

fn split_time(line: &str) -> Option<(Duration, &str)> {
    let line = line.trim_start().strip_prefix('[')?;
    let (t, rest) = line.split_once("s]")?;
    let secs: f64 = t.trim().parse().ok()?;
    Some((Duration::from_secs_f64(secs), rest.trim()))
}

/// Bytes from the first `[..]` group at or after `from` in `s`.
fn bytes_after<'a>(s: &'a str, from: &str) -> Option<(Vec<u8>, &'a str)> {
    let start = s.find(from)? + from.len();
    let tail = &s[start..];
    let open = tail.find('[')?;
    let close = tail[open..].find(']')? + open;
    let bytes = tail[open + 1..close]
        .split(',')
        .map(|b| u8::from_str_radix(b.trim(), 16))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    Some((bytes, &tail[close + 1..]))
}

fn uuid_in_parens(s: &str) -> Option<u16> {
    let open = s.find('(')?;
    u16::from_str_radix(s.get(open + 1..open + 5)?, 16).ok()
}

fn events(rest: &str) -> Vec<DeviceEvent> {
    let decoded = |uuid: u16, bytes: &[u8]| protocol::decode(uuid, bytes).into_iter().collect::<Vec<_>>();
    if let Some(r) = rest.strip_prefix("READ ") {
        let Some(uuid) = r.split(" = ").next().and_then(|n| uuid_in_parens(&n[n.rfind('(').unwrap_or(0)..])) else {
            return vec![];
        };
        return bytes_after(r, "=").map(|(b, _)| decoded(uuid, &b)).unwrap_or_default();
    }
    if let Some(r) = rest.strip_prefix("N ") {
        let Some(uuid) = r.get(..4).and_then(|u| u16::from_str_radix(u, 16).ok()) else { return vec![] };
        return bytes_after(r, "").map(|(b, _)| decoded(uuid, &b)).unwrap_or_default();
    }
    if let Some(r) = rest.strip_prefix("POSTURE -> ") {
        return bytes_after(r, "").map(|(b, _)| decoded(protocol::POSTURE, &b)).unwrap_or_default();
    }
    if let Some(r) = rest.strip_prefix("A ") {
        let nums: Vec<f32> = r.split_whitespace().take(3).filter_map(|n| n.parse().ok()).collect();
        return match nums.as_slice() {
            [a, b, c] => vec![DeviceEvent::Angle([*a, *b, *c])],
            _ => vec![],
        };
    }
    if let Some(r) = rest.strip_prefix("PWR ") {
        let mut out = vec![];
        if let Some((b, tail)) = bytes_after(r, "battery") {
            out.extend(decoded(protocol::BATTERY, &b));
            if let Some((c, _)) = bytes_after(tail, "charging") {
                out.extend(decoded(protocol::CHARGING, &c));
            }
        }
        return out;
    }
    if rest.starts_with("CAL +") {
        return bytes_after(rest, "bac2 = Some(").map(|(b, _)| decoded(protocol::CALIBRATION_STATE, &b)).unwrap_or_default();
    }
    if rest == "LINK DOWN" {
        return vec![DeviceEvent::Disconnected];
    }
    vec![]
}
