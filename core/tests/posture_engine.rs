//! The Posture engine seam (spec §6, §9): device events and user intents in, a snapshot of what to
//! show, device commands and Statistics out.

use std::time::Duration;

use chrono::{NaiveDate, NaiveDateTime};
use desk_upright_core::clock::Clock;
use desk_upright_core::device::{Battery, CalibrationState, DeviceCommand, DeviceEvent, RawPosture};
use desk_upright_core::posture::{CalibrationStep, Mode, PostureEngine};

fn at(h: u32, m: u32, s: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 12, 4).unwrap().and_hms_opt(h, m, s).unwrap()
}

const CALIBRATED: CalibrationState = CalibrationState::Calibrated { upright: 25.0, threshold: 40.0, lower: 7.0 };

/// Drives a Posture engine with a clock that only moves when told to.
struct Session {
    engine: PostureEngine,
    now: Clock,
}

impl Session {
    /// Connected at 10:00:00 to a calibrated Device, off the charger, sitting upright.
    fn connected() -> Self {
        let mut s = Self::bare();
        s.engine.session_started(s.now);
        for ev in [
            DeviceEvent::Calibration(CALIBRATED),
            DeviceEvent::Charging(false),
            DeviceEvent::Battery(Battery::Percent(80)),
            DeviceEvent::Vibration(true),
            DeviceEvent::Delay(15),
            DeviceEvent::Posture(RawPosture::Upright),
            DeviceEvent::Angle([26.0, 0.0, 0.0]),
        ] {
            s.event(ev);
        }
        s
    }

    fn bare() -> Self {
        let now = Clock::new(Duration::from_secs(1000), at(10, 0, 0));
        Self { engine: PostureEngine::new(), now }
    }

    fn event(&mut self, ev: DeviceEvent) {
        self.engine.on_device(ev, self.now);
    }

    /// Let time pass in 250 ms ticks, as the runtime does.
    fn wait(&mut self, d: Duration) {
        let step = Duration::from_millis(250);
        let mut left = d;
        while left > Duration::ZERO {
            let s = step.min(left);
            self.now = self.now.plus(s);
            self.engine.tick(self.now);
            left -= s;
        }
    }

    fn secs(&mut self, s: f64) {
        self.wait(Duration::from_secs_f64(s));
    }

    fn mode(&self) -> Mode {
        self.engine.snapshot(self.now).mode
    }

    fn slouch(&mut self) {
        self.event(DeviceEvent::Posture(RawPosture::Slouching));
        self.event(DeviceEvent::Angle([45.0, 0.0, 0.0]));
    }

    fn sit_up(&mut self) {
        self.event(DeviceEvent::Posture(RawPosture::Upright));
        self.event(DeviceEvent::Angle([26.0, 0.0, 0.0]));
    }
}

#[test]
fn a_calibrated_device_reporting_upright_shows_upright() {
    let s = Session::connected();
    assert_eq!(s.mode(), Mode::Upright);
}

#[test]
fn slouching_shows_only_after_it_has_held_for_three_seconds() {
    let mut s = Session::connected();
    s.slouch();
    s.secs(2.75);
    assert_eq!(s.mode(), Mode::Upright);
    s.secs(0.25);
    assert_eq!(s.mode(), Mode::Slouching);
}

#[test]
fn a_slouch_shorter_than_three_seconds_never_shows() {
    let mut s = Session::connected();
    s.slouch();
    s.secs(2.0);
    s.sit_up();
    s.secs(5.0);
    assert_eq!(s.mode(), Mode::Upright);
}

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 4).unwrap()
}

#[test]
fn statistics_credit_a_slouch_from_when_it_began_not_when_it_showed() {
    let mut s = Session::connected();
    s.secs(60.0);
    s.slouch();
    s.secs(10.0);
    s.sit_up();
    s.secs(30.0);
    let day = s.engine.statistics().day(today());
    assert_eq!((day.upright_s, day.slouch_s), (90.0, 10.0));
}

#[test]
fn a_slouch_that_never_showed_counts_as_upright_time() {
    let mut s = Session::connected();
    s.slouch();
    s.secs(2.0);
    s.sit_up();
    s.secs(8.0);
    let day = s.engine.statistics().day(today());
    assert_eq!((day.upright_s, day.slouch_s), (10.0, 0.0));
}

#[test]
fn a_session_across_midnight_is_split_at_midnight() {
    let mut s = Session::bare();
    s.now = Clock::new(Duration::from_secs(1000), at(23, 59, 0));
    s.engine.session_started(s.now);
    s.event(DeviceEvent::Calibration(CALIBRATED));
    s.event(DeviceEvent::Charging(false));
    s.event(DeviceEvent::Posture(RawPosture::Upright));
    s.event(DeviceEvent::Angle([26.0, 0.0, 0.0]));
    s.secs(90.0);
    let tomorrow = today().succ_opt().unwrap();
    assert_eq!(s.engine.statistics().day(today()).upright_s, 60.0);
    assert_eq!(s.engine.statistics().day(tomorrow).upright_s, 30.0);
}

fn counted(s: &Session) -> (f64, f64) {
    let d = s.engine.statistics().day(today());
    (d.upright_s, d.slouch_s)
}

#[test]
fn on_the_charger_shows_charging_and_counts_nothing() {
    let mut s = Session::connected();
    s.event(DeviceEvent::Charging(true));
    s.event(DeviceEvent::Calibration(CalibrationState::NotCalibrated));
    s.secs(60.0);
    assert_eq!(s.mode(), Mode::Charging);
    assert_eq!(counted(&s), (0.0, 0.0));
}

#[test]
fn coming_off_the_charger_does_not_flash_not_calibrated_and_suggests_recalibrating() {
    let mut s = Session::connected();
    s.event(DeviceEvent::Charging(true));
    s.event(DeviceEvent::Calibration(CalibrationState::NotCalibrated));
    s.secs(60.0);
    s.event(DeviceEvent::Charging(false));
    assert_ne!(s.mode(), Mode::NotCalibrated);
    s.secs(0.01);
    s.event(DeviceEvent::Calibration(CALIBRATED));
    assert_eq!(s.mode(), Mode::Upright);
    assert!(s.engine.snapshot(s.now).recalibrate_reminder);
}

#[test]
fn not_calibrated_off_the_charger_shows_and_counts_nothing() {
    let mut s = Session::connected();
    s.event(DeviceEvent::Calibration(CalibrationState::NotCalibrated));
    s.secs(60.0);
    assert_eq!(s.mode(), Mode::NotCalibrated);
    assert_eq!(counted(&s), (0.0, 0.0));
}

#[test]
fn far_past_the_threshold_for_three_seconds_is_not_worn_and_not_counted() {
    let mut s = Session::connected();
    // Threshold 40°: lying on a desk reads far beyond 40 + 35.
    s.event(DeviceEvent::Posture(RawPosture::Slouching));
    s.event(DeviceEvent::Angle([80.0, 0.0, 0.0]));
    s.secs(3.0);
    assert_eq!(s.mode(), Mode::NotWorn);
    s.secs(60.0);
    let (_, slouch) = counted(&s);
    assert!(slouch <= 3.0, "only the debounce window may count, got {slouch}");
}

#[test]
fn below_the_lower_bound_is_not_worn() {
    let mut s = Session::connected();
    s.event(DeviceEvent::Angle([5.0, 0.0, 0.0]));
    s.secs(3.0);
    assert_eq!(s.mode(), Mode::NotWorn);
    s.event(DeviceEvent::Angle([26.0, 0.0, 0.0]));
    s.secs(3.0);
    assert_eq!(s.mode(), Mode::Upright);
}

#[test]
fn nothing_counts_after_the_session_ends() {
    let mut s = Session::connected();
    s.secs(10.0);
    s.engine.session_ended(s.now);
    s.secs(60.0);
    assert_eq!(counted(&s), (10.0, 0.0));
}

#[test]
fn lean_progress_runs_from_upright_to_the_threshold() {
    let mut s = Session::connected();
    s.event(DeviceEvent::Angle([32.5, 0.0, 0.0]));
    let snap = s.engine.snapshot(s.now);
    assert_eq!((snap.lean, snap.over_threshold), (0.5, false));
    s.event(DeviceEvent::Angle([40.0, 0.0, 0.0]));
    let snap = s.engine.snapshot(s.now);
    assert_eq!((snap.lean, snap.over_threshold), (1.0, false));
    s.event(DeviceEvent::Angle([20.0, 0.0, 0.0]));
    assert_eq!(s.engine.snapshot(s.now).lean, 0.0);
}

#[test]
fn lean_progress_keeps_growing_past_the_threshold_up_to_a_limit() {
    let mut s = Session::connected();
    // Upright 25°, threshold 40°: a quarter of the span past it.
    s.event(DeviceEvent::Angle([43.75, 0.0, 0.0]));
    let snap = s.engine.snapshot(s.now);
    assert_eq!((snap.lean, snap.over_threshold), (1.25, true));
    s.event(DeviceEvent::Angle([60.0, 0.0, 0.0]));
    let far = s.engine.snapshot(s.now).lean;
    s.event(DeviceEvent::Angle([75.0, 0.0, 0.0]));
    let further = s.engine.snapshot(s.now).lean;
    assert!(far > 1.25);
    assert_eq!(far, further);
}

fn step(s: &Session) -> CalibrationStep {
    s.engine.snapshot(s.now).calibration
}

#[test]
fn calibrating_counts_down_then_writes_and_confirms_from_the_device() {
    let mut s = Session::connected();
    s.engine.calibrate(s.now);
    assert_eq!(step(&s), CalibrationStep::Countdown(3));
    assert_eq!(s.mode(), Mode::Calibrating);
    s.secs(1.0);
    assert_eq!(step(&s), CalibrationStep::Countdown(2));
    s.secs(1.0);
    assert_eq!(step(&s), CalibrationStep::Countdown(1));
    assert!(s.engine.take_commands().is_empty());
    s.secs(1.0);
    assert_eq!(s.engine.take_commands(), vec![DeviceCommand::Calibrate]);
    assert_eq!(step(&s), CalibrationStep::Calibrating);
    s.event(DeviceEvent::Calibration(CalibrationState::NotCalibrated));
    s.event(DeviceEvent::Calibration(CalibrationState::Calibrating));
    s.secs(1.7);
    assert_eq!(s.mode(), Mode::Calibrating);
    s.event(DeviceEvent::Calibration(CalibrationState::Calibrated { upright: 30.0, threshold: 45.0, lower: 12.0 }));
    assert_eq!(step(&s), CalibrationStep::Done);
    s.secs(2.0);
    assert_eq!(step(&s), CalibrationStep::Idle);
    assert_eq!(s.mode(), Mode::Upright);
}

#[test]
fn the_indicator_holds_still_while_the_device_calibrates() {
    let mut s = Session::connected();
    s.event(DeviceEvent::Angle([32.5, 0.0, 0.0]));
    s.engine.calibrate(s.now);
    s.secs(3.0);
    let before = s.engine.snapshot(s.now);
    s.event(DeviceEvent::Calibration(CalibrationState::Calibrating));
    s.event(DeviceEvent::Angle([154.2, -4.6, -178.0]));
    let during = s.engine.snapshot(s.now);
    assert_eq!((during.lean, during.tilt), (before.lean, before.tilt));
}

#[test]
fn calibration_that_never_confirms_fails_after_five_seconds() {
    let mut s = Session::connected();
    s.engine.calibrate(s.now);
    s.secs(3.0);
    s.engine.take_commands();
    s.secs(4.75);
    assert_eq!(step(&s), CalibrationStep::Calibrating);
    s.secs(0.25);
    assert_eq!(step(&s), CalibrationStep::Failed);
    assert_eq!(s.mode(), Mode::Upright);
}

#[test]
fn a_failed_calibrate_write_fails_the_calibration() {
    let mut s = Session::connected();
    s.engine.calibrate(s.now);
    s.secs(3.0);
    let cmd = s.engine.take_commands()[0];
    s.engine.command_finished(cmd, false, s.now);
    assert_eq!(step(&s), CalibrationStep::Failed);
}

#[test]
fn calibrating_clears_the_recalibrate_reminder() {
    let mut s = Session::connected();
    s.event(DeviceEvent::Charging(true));
    s.event(DeviceEvent::Charging(false));
    assert!(s.engine.snapshot(s.now).recalibrate_reminder);
    s.engine.calibrate(s.now);
    s.secs(3.0);
    s.event(DeviceEvent::Calibration(CalibrationState::Calibrating));
    s.event(DeviceEvent::Calibration(CALIBRATED));
    assert!(!s.engine.snapshot(s.now).recalibrate_reminder);
}

#[test]
fn the_reminder_can_be_dismissed() {
    let mut s = Session::connected();
    s.event(DeviceEvent::Charging(true));
    s.event(DeviceEvent::Charging(false));
    s.engine.dismiss_reminder();
    assert!(!s.engine.snapshot(s.now).recalibrate_reminder);
}

#[test]
fn calibrate_is_unavailable_on_the_charger_but_available_when_not_worn() {
    let mut s = Session::connected();
    s.event(DeviceEvent::Charging(true));
    s.engine.calibrate(s.now);
    assert_eq!(step(&s), CalibrationStep::Idle);
    s.event(DeviceEvent::Charging(false));
    s.event(DeviceEvent::Angle([90.0, 0.0, 0.0]));
    s.secs(3.0);
    assert_eq!(s.mode(), Mode::NotWorn);
    s.engine.calibrate(s.now);
    assert_eq!(step(&s), CalibrationStep::Countdown(3));
}

#[test]
fn time_spent_calibrating_is_not_counted() {
    let mut s = Session::connected();
    s.engine.calibrate(s.now);
    s.secs(3.0);
    s.event(DeviceEvent::Calibration(CalibrationState::Calibrating));
    s.secs(2.0);
    s.event(DeviceEvent::Calibration(CALIBRATED));
    s.secs(1.5);
    assert_eq!(step(&s), CalibrationStep::Idle);
    // The countdown counts (the wearer is sitting up); writing until "Calibrated" fades doesn't.
    assert_eq!(counted(&s), (3.0, 0.0));
}

#[test]
fn the_buzz_countdown_runs_from_when_the_slouch_began() {
    let mut s = Session::connected();
    s.slouch();
    s.secs(3.0);
    assert_eq!(s.engine.snapshot(s.now).buzz_in, Some(12));
    s.secs(11.5);
    assert_eq!(s.engine.snapshot(s.now).buzz_in, Some(1));
}

#[test]
fn there_is_no_buzz_countdown_while_vibration_is_off() {
    let mut s = Session::connected();
    s.event(DeviceEvent::Vibration(false));
    s.slouch();
    s.secs(4.0);
    assert_eq!(s.engine.snapshot(s.now).buzz_in, None);
}

#[test]
fn a_buzz_is_shown_briefly_and_counted_once() {
    let mut s = Session::connected();
    s.slouch();
    s.secs(15.0);
    s.event(DeviceEvent::Posture(RawPosture::Buzzing));
    s.event(DeviceEvent::Posture(RawPosture::Buzzing));
    let snap = s.engine.snapshot(s.now);
    assert!(snap.buzzing);
    assert_eq!(snap.buzz_count, 1);
    assert_eq!(snap.buzz_in, None);
    s.event(DeviceEvent::Posture(RawPosture::Slouching));
    s.secs(2.0);
    assert!(!s.engine.snapshot(s.now).buzzing);
    assert_eq!(s.mode(), Mode::Slouching);
    assert_eq!(s.engine.statistics().day(today()).buzzes, 1);
}

#[test]
fn the_shown_posture_reports_how_long_it_has_held_since_it_began() {
    let mut s = Session::connected();
    s.secs(30.0);
    s.slouch();
    s.secs(5.0);
    assert_eq!(s.engine.snapshot(s.now).held, Duration::from_secs(5));
}

#[test]
fn a_zero_battery_reading_right_after_connecting_is_ignored() {
    let mut s = Session::bare();
    s.engine.session_started(s.now);
    s.event(DeviceEvent::Battery(Battery::Unknown));
    assert_eq!(s.engine.snapshot(s.now).battery, None);
    s.event(DeviceEvent::Battery(Battery::Percent(60)));
    s.event(DeviceEvent::Battery(Battery::Unknown));
    assert_eq!(s.engine.snapshot(s.now).battery, Some(60));
}

#[test]
fn switching_vibration_shows_at_once_and_sends_the_command() {
    let mut s = Session::connected();
    s.engine.set_vibration(false, s.now);
    assert_eq!(s.engine.snapshot(s.now).vibration, Some(false));
    assert_eq!(s.engine.take_commands(), vec![DeviceCommand::SetVibration(false)]);
}

#[test]
fn a_failed_vibration_write_reverts_and_says_why() {
    let mut s = Session::connected();
    s.engine.set_vibration(false, s.now);
    let cmd = s.engine.take_commands()[0];
    s.engine.command_finished(cmd, false, s.now);
    let snap = s.engine.snapshot(s.now);
    assert_eq!(snap.vibration, Some(true));
    assert_eq!(snap.problem.as_deref(), Some("Couldn't change Vibration. Try again."));
    s.secs(5.0);
    assert_eq!(s.engine.snapshot(s.now).problem, None);
}

#[test]
fn changing_the_delay_shows_at_once_and_reverts_if_the_write_fails() {
    let mut s = Session::connected();
    s.engine.set_delay(30, s.now);
    assert_eq!(s.engine.snapshot(s.now).delay, Some(30));
    let cmd = s.engine.take_commands()[0];
    assert_eq!(cmd, DeviceCommand::SetDelay(30));
    s.engine.command_finished(cmd, false, s.now);
    let snap = s.engine.snapshot(s.now);
    assert_eq!(snap.delay, Some(15));
    assert_eq!(snap.problem.as_deref(), Some("Couldn't change the delay. Try again."));
}
