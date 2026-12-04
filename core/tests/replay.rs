//! The Posture engine seam, fed by recorded probe logs from a real GO 2 (firmware B 2.6.7).

use std::time::Duration;

use chrono::NaiveDate;
use desk_upright_core::clock::Clock;
use desk_upright_core::device::CalibrationState;
use desk_upright_core::posture::{CalibrationStep, Mode, PostureEngine};
use desk_upright_core::replay::{self, Timed};

const RUN2: &str = include_str!("fixtures/run2-angles-calibration-charger.txt");
const RUN1: &str = include_str!("fixtures/run1-dump.txt");

struct Replay {
    engine: PostureEngine,
    timeline: Vec<Timed>,
    next: usize,
    start: Clock,
    now: Clock,
}

impl Replay {
    fn of(log: &str) -> Self {
        let timeline = replay::parse(log);
        let start = Clock::new(
            Duration::ZERO,
            NaiveDate::from_ymd_opt(2026, 12, 4).unwrap().and_hms_opt(10, 0, 0).unwrap(),
        );
        let mut engine = PostureEngine::new();
        engine.session_started(start);
        Self { engine, timeline, next: 0, start, now: start }
    }

    /// Play the log up to `t` seconds, ticking every 250 ms between events like the runtime does.
    fn until(&mut self, t: f64) -> &mut Self {
        self.until_watching(t, |_| {});
        self
    }

    fn until_watching(&mut self, t: f64, mut watch: impl FnMut(Mode)) {
        let end = Duration::from_secs_f64(t);
        while self.now.mono < end {
            let tick = (self.now.mono + Duration::from_millis(250)).min(end);
            while self.next < self.timeline.len() && self.timeline[self.next].at <= tick {
                let ev = self.timeline[self.next];
                let at = self.start.plus(ev.at);
                if at.mono > self.now.mono {
                    self.now = at;
                }
                self.engine.on_device(ev.event, self.now);
                self.next += 1;
                watch(self.engine.snapshot(self.now).mode);
            }
            self.now = self.start.plus(tick);
            self.engine.tick(self.now);
            watch(self.engine.snapshot(self.now).mode);
        }
    }

    fn mode(&self) -> Mode {
        self.engine.snapshot(self.now).mode
    }
}

#[test]
fn the_log_decodes_into_the_device_state_read_after_connecting() {
    let timeline = replay::parse(RUN1);
    assert!(timeline.iter().any(|t| t.event
        == desk_upright_core::device::DeviceEvent::Calibration(CalibrationState::Calibrated {
            upright: 26.4,
            threshold: 41.4,
            lower: 8.4
        })));
}

#[test]
fn a_real_device_reads_as_upright_after_connecting() {
    let mut r = Replay::of(RUN2);
    r.until(10.0);
    assert_eq!(r.mode(), Mode::Upright);
}

#[test]
fn threshold_chatter_on_a_real_device_does_not_flicker_the_shown_posture() {
    // 293.9 s – 299.6 s: bac3 flips eleven times in under six seconds.
    let mut r = Replay::of(RUN2);
    r.until(293.0);
    let mut changes = 0;
    let mut last = r.mode();
    r.until_watching(299.65, |m| {
        if m != last {
            changes += 1;
            last = m;
        }
    });
    assert!(changes <= 1, "shown Posture changed {changes} times");
}

#[test]
fn a_real_device_buzzes_fifteen_seconds_into_a_slouch_and_it_counts_once() {
    let mut r = Replay::of(RUN2);
    r.until(81.0);
    assert_eq!(r.mode(), Mode::Slouching);
    assert_eq!(r.engine.snapshot(r.now).buzz_count, 0);
    r.until(82.0);
    let snap = r.engine.snapshot(r.now);
    assert_eq!(snap.buzz_count, 1);
    assert!(snap.buzzing);
}

#[test]
fn a_real_calibration_confirms_and_moves_the_upright_angle() {
    let mut r = Replay::of(RUN2);
    // The probe wrote bac1 at 197.93 s; pressing Calibrate 3 s earlier lines the countdown up with it.
    r.until(194.93);
    r.engine.calibrate(r.now);
    r.until(197.95);
    assert_eq!(r.engine.snapshot(r.now).calibration, CalibrationStep::Calibrating);
    r.until(199.7);
    assert_eq!(r.engine.snapshot(r.now).calibration, CalibrationStep::Done);
    r.until(202.0);
    assert_eq!(r.engine.snapshot(r.now).calibration, CalibrationStep::Idle);
    assert_eq!(r.mode(), Mode::Upright);
}

#[test]
fn a_real_charger_pauses_posture_and_suggests_recalibrating_afterwards() {
    let mut r = Replay::of(RUN2);
    r.until(301.0);
    assert_eq!(r.mode(), Mode::Charging);
    let counted = r.engine.statistics().day(NaiveDate::from_ymd_opt(2026, 12, 4).unwrap());
    r.until(330.0);
    let later = r.engine.statistics().day(NaiveDate::from_ymd_opt(2026, 12, 4).unwrap());
    assert_eq!((later.upright_s, later.slouch_s), (counted.upright_s, counted.slouch_s));
    r.until(338.0);
    assert_eq!(r.mode(), Mode::Upright);
    assert!(r.engine.snapshot(r.now).recalibrate_reminder);
}
