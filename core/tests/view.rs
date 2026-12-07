//! The view seam (spec §7): what the Indicator and flyout show, built from a Posture engine
//! snapshot.

use std::time::Duration;

use chrono::{NaiveDate, NaiveDateTime};
use desk_upright_core::clock::Clock;
use desk_upright_core::connection::ConnState;
use desk_upright_core::device::{Battery, CalibrationState, DeviceEvent, DeviceId, RawPosture};
use desk_upright_core::posture::PostureEngine;
use desk_upright_core::statistics::Statistics;
use desk_upright_core::store::Settings;
use desk_upright_core::view::{self, ViewState};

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
