//! The Connection manager seam (spec §5): the Connection lifecycle as inputs in, effects out.

use std::time::Duration;

use desk_upright_core::connection::{ConnState, ConnectionManager, Effect, Input};
use desk_upright_core::device::{Advert, DeviceId};

fn go2(id: &str) -> Advert {
    Advert { id: DeviceId(id.into()), name: "UprightGO2".into(), rssi: Some(-60) }
}

fn id(s: &str) -> DeviceId {
    DeviceId(s.into())
}

/// A Connection manager with a clock that only moves when told to.
struct Lifecycle {
    cm: ConnectionManager,
    now: Duration,
    effects: Vec<Effect>,
}

impl Lifecycle {
    fn remembering(device: Option<&str>, connect_automatically: bool) -> Self {
        let mut cm = ConnectionManager::new(device.map(id));
        let now = Duration::from_secs(100);
        let effects = cm.start(connect_automatically, now);
        Self { cm, now, effects }
    }

    fn input(&mut self, i: Input) -> &mut Self {
        self.effects = self.cm.handle(i, self.now);
        self
    }

    fn wait(&mut self, secs: f64) -> &mut Self {
        let end = self.now + Duration::from_secs_f64(secs);
        self.effects.clear();
        while self.now < end {
            self.now = (self.now + Duration::from_millis(250)).min(end);
            let e = self.cm.handle(Input::Tick, self.now);
            self.effects.extend(e);
        }
        self
    }

    fn state(&self) -> ConnState {
        self.cm.state()
    }

    /// The attempt number of the Connect effect just emitted.
    fn attempt(&self) -> u64 {
        self.effects
            .iter()
            .find_map(|e| match e {
                Effect::Connect { attempt, .. } => Some(*attempt),
                _ => None,
            })
            .expect("a Connect effect")
    }

    /// Remembered GO 2 advertises and the connection succeeds.
    fn connected(device: &str) -> Self {
        let mut l = Self::remembering(Some(device), true);
        l.input(Input::Advert(go2(device)));
        let attempt = l.attempt();
        l.input(Input::ConnectSucceeded { attempt });
        assert_eq!(l.state(), ConnState::Connected(id(device)));
        l
    }
}

#[test]
fn first_run_starts_not_connected() {
    let l = Lifecycle::remembering(None, true);
    assert_eq!(l.state(), ConnState::NotConnected { not_found: false });
    assert!(l.effects.is_empty());
}

#[test]
fn with_a_remembered_device_startup_goes_looking() {
    let l = Lifecycle::remembering(Some("A"), true);
    assert_eq!(l.state(), ConnState::Looking);
    assert_eq!(l.effects, vec![Effect::StartScan]);
}

#[test]
fn with_connect_automatically_off_startup_stays_not_connected() {
    let l = Lifecycle::remembering(Some("A"), false);
    assert_eq!(l.state(), ConnState::NotConnected { not_found: false });
}

#[test]
fn looking_has_no_time_limit_and_connects_when_the_remembered_device_advertises() {
    let mut l = Lifecycle::remembering(Some("A"), true);
    l.wait(3600.0);
    assert_eq!(l.state(), ConnState::Looking);
    l.input(Input::Advert(go2("other")));
    assert_eq!(l.state(), ConnState::Looking);
    l.input(Input::Advert(go2("A")));
    assert_eq!(l.state(), ConnState::Connecting(id("A")));
    assert!(l.effects.contains(&Effect::StopScan));
    assert!(l.effects.iter().any(|e| matches!(e, Effect::Connect { id: d, .. } if *d == id("A"))));
}

#[test]
fn a_failed_connect_while_looking_keeps_looking() {
    let mut l = Lifecycle::remembering(Some("A"), true);
    l.input(Input::Advert(go2("A")));
    let attempt = l.attempt();
    l.input(Input::ConnectFailed { attempt });
    assert_eq!(l.state(), ConnState::Looking);
    assert_eq!(l.effects, vec![Effect::StartScan]);
}

#[test]
fn disconnect_releases_the_device_and_nothing_reconnects() {
    let mut l = Lifecycle::connected("A");
    l.input(Input::Disconnect);
    assert_eq!(l.state(), ConnState::NotConnected { not_found: false });
    assert_eq!(l.effects, vec![Effect::Disconnect]);
    l.wait(600.0);
    l.input(Input::Advert(go2("A")));
    assert_eq!(l.state(), ConnState::NotConnected { not_found: false });
    assert!(l.effects.is_empty());
}

#[test]
fn stop_looking_ends_looking() {
    let mut l = Lifecycle::remembering(Some("A"), true);
    l.input(Input::StopLooking);
    assert_eq!(l.state(), ConnState::NotConnected { not_found: false });
    assert_eq!(l.effects, vec![Effect::StopScan]);
}

#[test]
fn connect_after_a_disconnect_goes_looking_for_the_remembered_device() {
    let mut l = Lifecycle::connected("A");
    l.input(Input::Disconnect);
    l.input(Input::Connect);
    assert_eq!(l.state(), ConnState::Looking);
    assert_eq!(l.effects, vec![Effect::StartScan]);
}

#[test]
fn a_dropped_connection_tries_once_to_reconnect() {
    let mut l = Lifecycle::connected("A");
    l.input(Input::LinkDropped);
    assert_eq!(l.state(), ConnState::Reconnecting(id("A")));
    let attempt = l.attempt();
    l.input(Input::ConnectSucceeded { attempt });
    assert_eq!(l.state(), ConnState::Connected(id("A")));
}

#[test]
fn when_reconnecting_fails_it_goes_looking_without_retrying() {
    let mut l = Lifecycle::connected("A");
    l.input(Input::LinkDropped);
    let attempt = l.attempt();
    l.input(Input::ConnectFailed { attempt });
    assert_eq!(l.state(), ConnState::Looking);
    assert_eq!(l.effects, vec![Effect::StartScan]);
}

#[test]
fn ten_seconds_of_silence_counts_as_a_dropped_connection() {
    let mut l = Lifecycle::connected("A");
    l.wait(5.0).input(Input::Notification);
    l.wait(9.75);
    assert_eq!(l.state(), ConnState::Connected(id("A")));
    l.wait(0.25);
    assert_eq!(l.state(), ConnState::Reconnecting(id("A")));
    assert!(l.effects.iter().any(|e| matches!(e, Effect::Connect { .. })));
}

#[test]
fn silence_on_the_charger_is_not_a_dropped_connection() {
    let mut l = Lifecycle::connected("A");
    l.input(Input::OnCharger(true));
    l.wait(30.0);
    assert_eq!(l.state(), ConnState::Connected(id("A")));
}

#[test]
fn resuming_from_sleep_reconnects() {
    let mut l = Lifecycle::connected("A");
    l.input(Input::Resumed);
    assert_eq!(l.state(), ConnState::Reconnecting(id("A")));
}

#[test]
fn cancel_while_connecting_stops_and_nothing_reconnects() {
    let mut l = Lifecycle::remembering(Some("A"), true);
    l.input(Input::Advert(go2("A")));
    let attempt = l.attempt();
    l.input(Input::Cancel);
    assert_eq!(l.state(), ConnState::NotConnected { not_found: false });
    assert_eq!(l.effects, vec![Effect::AbortConnect]);
    l.input(Input::ConnectSucceeded { attempt });
    assert_eq!(l.state(), ConnState::NotConnected { not_found: false });
}

#[test]
fn cancel_while_reconnecting_stops() {
    let mut l = Lifecycle::connected("A");
    l.input(Input::LinkDropped);
    l.input(Input::Cancel);
    assert_eq!(l.state(), ConnState::NotConnected { not_found: false });
}

#[test]
fn a_stale_connect_result_is_ignored() {
    let mut l = Lifecycle::remembering(Some("A"), true);
    l.input(Input::Advert(go2("A")));
    let first = l.attempt();
    l.input(Input::ConnectFailed { attempt: first });
    l.input(Input::Advert(go2("A")));
    l.input(Input::ConnectFailed { attempt: first });
    assert_eq!(l.state(), ConnState::Connecting(id("A")));
}

fn adv(id: &str, rssi: i16) -> Advert {
    Advert { id: DeviceId(id.into()), name: format!("UprightGO2 {id}"), rssi: Some(rssi) }
}

#[test]
fn first_connect_takes_the_only_go2_in_range_and_remembers_it() {
    let mut l = Lifecycle::remembering(None, true);
    l.input(Input::Connect);
    assert_eq!(l.state(), ConnState::Searching);
    assert_eq!(l.effects, vec![Effect::StartScan]);
    l.input(Input::Advert(go2("A")));
    l.wait(2.0);
    assert_eq!(l.state(), ConnState::Connecting(id("A")));
    let attempt = l.attempt();
    l.input(Input::ConnectSucceeded { attempt });
    assert_eq!(l.state(), ConnState::Connected(id("A")));
    assert_eq!(l.effects, vec![Effect::Remember(Some(id("A")))]);
    assert_eq!(l.cm.remembered(), Some(&id("A")));
}

#[test]
fn several_go2s_in_range_offer_a_picker_strongest_signal_first() {
    let mut l = Lifecycle::remembering(None, true);
    l.input(Input::Connect);
    l.input(Input::Advert(adv("far", -90)));
    l.input(Input::Advert(adv("near", -50)));
    l.wait(2.0);
    assert_eq!(l.state(), ConnState::Picking(vec![adv("near", -50), adv("far", -90)]));
    assert!(l.effects.contains(&Effect::StopScan));
    l.input(Input::Pick(id("far")));
    assert_eq!(l.state(), ConnState::Connecting(id("far")));
}

#[test]
fn first_connect_with_nothing_in_range_is_not_found() {
    let mut l = Lifecycle::remembering(None, true);
    l.input(Input::Connect);
    l.wait(9.75);
    assert_eq!(l.state(), ConnState::Searching);
    l.wait(0.25);
    assert_eq!(l.state(), ConnState::NotConnected { not_found: true });
    assert_eq!(l.effects, vec![Effect::StopScan]);
}

#[test]
fn a_failed_first_connect_is_not_found_and_remembers_nothing() {
    let mut l = Lifecycle::remembering(None, true);
    l.input(Input::Connect);
    l.input(Input::Advert(go2("A")));
    l.wait(2.0);
    let attempt = l.attempt();
    l.input(Input::ConnectFailed { attempt });
    assert_eq!(l.state(), ConnState::NotConnected { not_found: true });
    assert_eq!(l.cm.remembered(), None);
}

#[test]
fn forgetting_the_device_releases_it_and_returns_to_first_run() {
    let mut l = Lifecycle::connected("A");
    l.input(Input::Forget);
    assert_eq!(l.state(), ConnState::NotConnected { not_found: false });
    assert_eq!(l.effects, vec![Effect::Disconnect, Effect::Remember(None)]);
    l.input(Input::Connect);
    assert_eq!(l.state(), ConnState::Searching);
}

#[test]
fn forgetting_while_looking_stops_looking() {
    let mut l = Lifecycle::remembering(Some("A"), true);
    l.input(Input::Forget);
    assert_eq!(l.effects, vec![Effect::StopScan, Effect::Remember(None)]);
}

#[test]
fn cancel_while_searching_stops_the_scan() {
    let mut l = Lifecycle::remembering(None, true);
    l.input(Input::Connect);
    l.input(Input::Cancel);
    assert_eq!(l.state(), ConnState::NotConnected { not_found: false });
    assert_eq!(l.effects, vec![Effect::StopScan]);
}
