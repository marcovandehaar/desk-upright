//! The view seam (spec §7): what the Indicator and flyout show, built from a Posture engine
//! snapshot.

use std::time::Duration;

use chrono::{NaiveDate, NaiveDateTime};
use desk_upright_core::clock::Clock;
use desk_upright_core::connection::ConnState;
use desk_upright_core::device::{Advert, Battery, CalibrationState, DeviceEvent, DeviceId, RawPosture};
use desk_upright_core::posture::PostureEngine;
use desk_upright_core::statistics::{DayRecord, Statistics};
use desk_upright_core::store::Settings;
use desk_upright_core::view::{self, StatsView, ViewState};

fn at(h: u32, m: u32, s: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 12, 4).unwrap().and_hms_opt(h, m, s).unwrap()
}

/// A Connected session with a calibrated Device, sitting upright, that the test drives.
struct Connected {
    engine: PostureEngine,
    now: Clock,
}

impl Connected {
    fn new() -> Self {
        let mut s = Self { engine: PostureEngine::new(), now: Clock::new(Duration::from_secs(1000), at(10, 0, 0)) };
        s.engine.session_started(s.now);
        for ev in [
            DeviceEvent::Calibration(CalibrationState::Calibrated { upright: 25.0, threshold: 40.0, lower: 7.0 }),
            DeviceEvent::Charging(false),
            DeviceEvent::Battery(Battery::Percent(80)),
            DeviceEvent::Vibration(true),
            DeviceEvent::Delay(15),
            DeviceEvent::Posture(RawPosture::Upright),
            DeviceEvent::Angle([26.0, 0.0, 0.0]),
        ] {
            s.event(ev);
        }
        s.wait(5.0);
        s
    }

    fn event(&mut self, ev: DeviceEvent) {
        self.engine.on_device(ev, self.now);
    }

    fn wait(&mut self, secs: f64) {
        let end = self.now.mono + Duration::from_secs_f64(secs);
        while self.now.mono < end {
            self.now = self.now.plus(Duration::from_millis(250).min(end - self.now.mono));
            self.engine.tick(self.now);
        }
    }

    /// Put on the charger, then take off again, as the Device reports it.
    fn charge_and_take_off(&mut self) {
        self.event(DeviceEvent::Charging(true));
        self.event(DeviceEvent::Calibration(CalibrationState::NotCalibrated));
        self.wait(10.0);
        self.event(DeviceEvent::Charging(false));
        self.event(DeviceEvent::Calibration(CalibrationState::Calibrated { upright: 25.0, threshold: 40.0, lower: 7.0 }));
        self.wait(5.0);
    }

    fn view(&self) -> ViewState {
        let snap = self.engine.snapshot(self.now);
        view::build(&ConnState::Connected(DeviceId("GO2".into())), Some(&snap), &Statistics::default(), &Settings::default(), self.now.local.date())
    }
}

#[test]
fn coming_off_the_charger_offers_the_recalibrate_reminder() {
    let mut s = Connected::new();
    assert!(!s.view().reminder);
    s.charge_and_take_off();
    assert!(s.view().reminder);
    assert_eq!(s.view().puck_detail, "Recalibrate?");
}

#[test]
fn the_reminder_is_not_offered_while_calibrating_or_back_on_the_charger() {
    let mut s = Connected::new();
    s.charge_and_take_off();
    s.engine.calibrate(s.now);
    s.wait(1.0);
    assert_eq!(s.view().calibration.step, "countdown");
    assert!(!s.view().reminder);

    let mut s = Connected::new();
    s.charge_and_take_off();
    s.event(DeviceEvent::Charging(true));
    s.wait(1.0);
    assert_eq!(s.view().mode, "charging");
    assert!(!s.view().reminder);
}

/// What the flyout shows while not Connected: no Posture session, nothing recorded.
fn not_connected(conn: ConnState) -> ViewState {
    view::build(&conn, None, &Statistics::default(), &Settings::default(), at(10, 0, 0).date())
}

#[test]
fn each_state_before_connected_offers_its_one_action() {
    let offered = |c| {
        let v = not_connected(c);
        (v.action, v.action_label)
    };
    let go2 = || DeviceId("GO2".into());
    assert_eq!(offered(ConnState::NotConnected { not_found: false }), ("connect", "Connect".into()));
    assert_eq!(offered(ConnState::NotConnected { not_found: true }), ("connect", "Try again".into()));
    assert_eq!(offered(ConnState::Searching), ("cancel", "Cancel".into()));
    assert_eq!(offered(ConnState::Picking(vec![])), ("cancel", "Cancel".into()));
    assert_eq!(offered(ConnState::Looking), ("stopLooking", "Stop looking".into()));
    assert_eq!(offered(ConnState::Connecting(go2())), ("cancel", "Cancel".into()));
    assert_eq!(offered(ConnState::Reconnecting(go2())), ("cancel", "Cancel".into()));
    assert_eq!(offered(ConnState::Connected(go2())), ("none", String::new()));
}

#[test]
fn the_picker_lists_the_go2s_in_range_as_found_with_their_signal() {
    let advert = |id: &str, name: &str, rssi| Advert { id: DeviceId(id.into()), name: name.into(), rssi: Some(rssi) };
    // The Connection manager hands them over strongest first.
    let v = not_connected(ConnState::Picking(vec![
        advert("near", "UprightGO2 near", -55),
        advert("mid", "UprightGO2 mid", -72),
        advert("far", "UprightGO2 far", -90),
    ]));
    assert_eq!(v.title, "Choose your GO 2");
    assert_eq!(v.detail, "3 GO 2s are in range. Pick the one you wear.");
    let rows: Vec<_> = v.candidates.iter().map(|c| (c.id.as_str(), c.name.as_str(), c.bars, c.signal)).collect();
    assert_eq!(
        rows,
        vec![
            ("near", "UprightGO2 near", 3, "Strong signal"),
            ("mid", "UprightGO2 mid", 2, "Fair signal"),
            ("far", "UprightGO2 far", 1, "Weak signal"),
        ]
    );
    // Waiting on the user, not on the radio: no spinner, and nothing for the puck to show yet.
    assert_eq!(v.mode, "off");
    assert!(!v.puck_visible);
}

#[test]
fn first_connect_shows_searching_then_not_found_without_the_puck() {
    let v = not_connected(ConnState::Searching);
    assert_eq!((v.title.as_str(), v.detail.as_str()), ("Connecting…", "Looking for your Upright GO 2."));
    assert_eq!(v.mode, "pending");
    assert!(!v.puck_visible);

    let v = not_connected(ConnState::NotConnected { not_found: true });
    assert_eq!(v.title, "Not found");
    assert_eq!(v.detail, "Your Upright GO 2 may be connected to the phone app. Close the app and try again.");
    assert!(!v.puck_visible);
}

// ---- Statistics (spec §9) ----

/// A day's record: `(days before 4 Dec 2026, upright minutes, slouching minutes, buzzes)`.
fn days_on_record(days: &[(u64, f64, f64, u32)]) -> Statistics {
    let today = at(10, 0, 0).date();
    Statistics::from_records(
        days.iter()
            .map(|&(back, up, sl, buzzes)| DayRecord {
                date: today - chrono::Days::new(back),
                upright_s: up * 60.0,
                slouch_s: sl * 60.0,
                buzzes,
            })
            .collect(),
    )
}

fn stats_of(stats: &Statistics) -> StatsView {
    view::build(&ConnState::Connected(DeviceId("GO2".into())), None, stats, &Settings::default(), at(10, 0, 0).date()).stats
}

#[test]
fn statistics_sum_up_today() {
    let s = stats_of(&days_on_record(&[(0, 185.0, 40.0, 3), (1, 300.0, 10.0, 9)]));
    assert!(!s.empty);
    assert_eq!(s.upright_pct, 82);
    assert_eq!((s.upright.as_str(), s.slouch.as_str()), ("3 h 5 min", "40 min"));
    assert_eq!(s.buzzes, "Buzzed 3 times");
    // The ratio bar: 185 of the 225 minutes upright.
    assert_eq!((s.upright_share, s.slouch_share), (37.0 / 45.0, 8.0 / 45.0));

    assert_eq!(stats_of(&days_on_record(&[(0, 30.0, 5.0, 1)])).buzzes, "Buzzed once");
    assert_eq!(stats_of(&days_on_record(&[(0, 30.0, 5.0, 0)])).buzzes, "No buzzes");
}

#[test]
fn a_day_with_nothing_recorded_is_empty() {
    // Yesterday doesn't count for today.
    let s = stats_of(&days_on_record(&[(1, 300.0, 10.0, 9)]));
    assert!(s.empty);
    assert_eq!(s.buzzes, "No buzzes");
    assert_eq!((s.upright_share, s.slouch_share), (0.0, 0.0));
}

#[test]
fn the_percentage_never_rounds_away_a_posture_that_happened() {
    // 99.8% upright still had a slouch in it; 0.2% upright still had some upright.
    assert_eq!(stats_of(&days_on_record(&[(0, 499.0, 1.0, 0)])).upright_pct, 99);
    assert_eq!(stats_of(&days_on_record(&[(0, 1.0, 499.0, 0)])).upright_pct, 1);
    assert_eq!(stats_of(&days_on_record(&[(0, 60.0, 0.0, 0)])).upright_pct, 100);
    assert_eq!(stats_of(&days_on_record(&[(0, 0.0, 60.0, 0)])).upright_pct, 0);
}

#[test]
fn the_week_runs_oldest_first_up_to_today() {
    // 4 Dec 2026 is a Friday.
    let s = stats_of(&days_on_record(&[]));
    let days: Vec<_> = s.week.iter().map(|d| (d.letter, d.today)).collect();
    assert_eq!(
        days,
        vec![("S", false), ("S", false), ("M", false), ("T", false), ("W", false), ("T", false), ("F", true)]
    );
}

#[test]
fn week_bars_are_scaled_to_a_working_day() {
    // Friday: nothing. Thursday: half a working day, a quarter of it slouching. Wednesday: all of it,
    // a sixth slouching.
    let s = stats_of(&days_on_record(&[(1, 180.0, 60.0, 0), (2, 400.0, 80.0, 0)]));
    let bar = |i: usize| (s.week[i].height, s.week[i].upright_share, s.week[i].slouch_share);
    assert_eq!(bar(6), (0.0, 0.0, 0.0));
    assert!(s.week[6].empty && !s.week[5].empty && !s.week[4].empty);
    assert_eq!(bar(5), (0.5, 0.75, 0.25));
    assert_eq!(bar(4), (1.0, 5.0 / 6.0, 1.0 / 6.0));
}

#[test]
fn a_day_longer_than_a_working_day_sets_the_scale() {
    // Monday: 10 hours fills the chart, and the other days shrink to match.
    let s = stats_of(&days_on_record(&[(4, 540.0, 60.0, 0), (1, 240.0, 60.0, 0)]));
    let bar = |i: usize| (s.week[i].height, s.week[i].upright_share, s.week[i].slouch_share);
    assert_eq!(bar(2), (1.0, 0.9, 0.1));
    assert_eq!(bar(5), (0.5, 0.8, 0.2));
}

#[test]
fn each_week_bar_says_what_it_shows() {
    let s = stats_of(&days_on_record(&[(0, 185.0, 40.0, 3), (1, 60.0, 0.0, 0)]));
    assert_eq!(s.week[6].summary, "Today: upright 3 h 5 min, slouching 40 min");
    assert_eq!(s.week[5].summary, "Thursday: upright 1 h, slouching 0 min");
    assert_eq!(s.week[4].summary, "Wednesday: nothing recorded");
}

#[test]
fn today_follows_sitting_and_slouching_as_it_happens() {
    let mut s = Connected::new();
    let stats = |s: &Connected| {
        view::build(&ConnState::Connected(DeviceId("GO2".into())), None, s.engine.statistics(), &Settings::default(), s.now.local.date()).stats
    };
    s.wait(595.0);
    assert_eq!((stats(&s).upright_pct, stats(&s).upright.as_str()), (100, "10 min"));

    s.event(DeviceEvent::Posture(RawPosture::Slouching));
    s.wait(300.0);
    let now = stats(&s);
    assert_eq!((now.upright_pct, now.slouch.as_str()), (67, "5 min"));
    // 15 minutes of an 8-hour chart, two thirds of it upright.
    let today = &now.week[6];
    assert_eq!((today.height, today.upright_share, today.slouch_share), (1.0 / 32.0, 2.0 / 3.0, 1.0 / 3.0));
}

#[test]
fn a_posture_held_under_a_minute_is_not_zero_minutes() {
    // 30 s upright, none slouching.
    let s = stats_of(&days_on_record(&[(0, 0.5, 0.0, 0)]));
    assert_eq!((s.upright.as_str(), s.slouch.as_str()), ("<1 min", "0 min"));
    assert_eq!(s.week[6].summary, "Today: upright <1 min, slouching 0 min");
}
