//! The Posture engine (spec §6, §9): debounce, Not worn, the Calibration flow, buzz detection, lean
//! progress and Statistics accounting. Pure logic over the Device event stream; time is passed in.

use std::time::Duration;

use chrono::NaiveDateTime;

use crate::clock::Clock;
use crate::device::{Battery, CalibrationState, DeviceCommand, DeviceEvent, RawPosture};
use crate::statistics::{Counted, Statistics};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Connected, but the Device hasn't reported a Posture yet.
    Waiting,
    Upright,
    Slouching,
    NotWorn,
    Charging,
    NotCalibrated,
    Calibrating,
}

/// Where the Calibration flow is (spec §6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalibrationStep {
    Idle,
    /// "Sit upright… 3", 2, 1.
    Countdown(u8),
    /// Written to the Device; waiting for it to confirm.
    Calibrating,
    /// "✓ Calibrated", briefly.
    Done,
    /// "Calibration didn't finish. Try again.", briefly.
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub mode: Mode,
    pub calibration: CalibrationStep,
    pub recalibrate_reminder: bool,
    /// 0 at the upright angle, 1 at the Slouching threshold, on up to [`LEAN_MAX`] past it.
    /// Follows the raw angle.
    pub lean: f32,
    /// How far the figure's torso leans, in degrees from upright.
    pub tilt: f32,
    /// The raw angle is past the Slouching threshold right now.
    pub over_threshold: bool,
    /// How long the shown Posture has held, counted from when the raw change began.
    pub held: Duration,
    /// Whole seconds until the Device buzzes, while Slouching with Vibration on.
    pub buzz_in: Option<u32>,
    /// The Device buzzed a moment ago.
    pub buzzing: bool,
    /// Buzzes this session; a change means "play the shake".
    pub buzz_count: u32,
    pub battery: Option<u8>,
    pub vibration: Option<bool>,
    pub delay: Option<u16>,
    /// A short explanation of something that just went wrong, e.g. a failed write.
    pub problem: Option<String>,
}

/// A raw Posture or Not-worn change must hold this long before what's shown follows it.
pub const DEBOUNCE: Duration = Duration::from_secs(3);
/// Not worn when the forward tilt is this far past the Slouching threshold.
pub const NOT_WORN_MARGIN: f32 = 35.0;
/// How far past the Slouching threshold lean progress goes, as a multiple of the upright-to-
/// threshold span: a third of it again. Further forward than that reads the same.
pub const LEAN_MAX: f32 = 4.0 / 3.0;
pub const COUNTDOWN: Duration = Duration::from_secs(3);
/// How long the Device may take to confirm a Calibration before we call it failed.
pub const CALIBRATION_TIMEOUT: Duration = Duration::from_secs(5);
const DONE_SHOWN: Duration = Duration::from_millis(1500);
const FAILED_SHOWN: Duration = Duration::from_secs(5);
const BUZZ_SHOWN: Duration = Duration::from_millis(1600);
const PROBLEM_SHOWN: Duration = Duration::from_secs(4);
/// `bad2` reports off-the-charger a moment before `bac2` returns to calibrated.
const OFF_CHARGER_GRACE: Duration = Duration::from_millis(1500);

/// A value that only changes after the new value has held for [`DEBOUNCE`].
#[derive(Clone, Copy, Debug)]
struct Debounced<T> {
    shown: Option<T>,
    /// When the shown value began (back-dated to the raw change).
    since: Duration,
    raw: Option<(T, Duration)>,
}

impl<T> Default for Debounced<T> {
    fn default() -> Self {
        Self { shown: None, since: Duration::ZERO, raw: None }
    }
}

impl<T: Copy + PartialEq> Debounced<T> {
    /// Feed a raw value. Returns true when the raw value just went back to what's shown.
    fn feed(&mut self, v: T, now: Duration) -> bool {
        if self.shown.is_none() {
            self.shown = Some(v);
            self.since = now;
        }
        if self.raw.map(|(r, _)| r) != Some(v) {
            self.raw = Some((v, now));
            return self.shown == Some(v);
        }
        false
    }

    /// Returns true when what's shown just changed.
    fn settle(&mut self, now: Duration) -> bool {
        match self.raw {
            Some((raw, since)) if Some(raw) != self.shown && now.saturating_sub(since) >= DEBOUNCE => {
                self.shown = Some(raw);
                self.since = since;
                true
            }
            _ => false,
        }
    }

    fn pending(&self) -> bool {
        matches!(self.raw, Some((r, _)) if Some(r) != self.shown)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pose {
    lean: f32,
    tilt: f32,
    over: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Flow {
    #[default]
    Idle,
    Countdown { started: Duration },
    /// `progressed`: the Device has reported something other than calibrated since the write.
    Writing { at: Duration, progressed: bool, hold: Pose },
    Done { at: Duration, hold: Pose },
    Failed { at: Duration },
}

#[derive(Default)]
pub struct PostureEngine {
    active: bool,
    flow: Flow,
    commands: Vec<DeviceCommand>,
    posture: Debounced<Counted>,
    worn: Debounced<bool>,
    calibration: Option<CalibrationState>,
    charging: Option<bool>,
    left_charger_at: Option<Duration>,
    reminder: bool,
    angle: Option<[f32; 3]>,
    last_raw: Option<RawPosture>,
    buzz_at: Option<Duration>,
    buzz_count: u32,
    battery: Option<u8>,
    vibration: Option<bool>,
    delay: Option<u16>,
    /// Values the user chose that the Device hasn't confirmed yet.
    vibration_wanted: Option<bool>,
    delay_wanted: Option<u16>,
    problem: Option<(&'static str, Duration)>,
    /// Counted time while a raw Posture change waits out the debounce; it goes to whichever Posture wins.
    pending: Vec<(NaiveDateTime, f64)>,
    last: Option<Clock>,
    stats: Statistics,
}

impl PostureEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Start from Statistics kept on disk.
    pub fn with_statistics(stats: Statistics) -> Self {
        Self { stats, ..Self::default() }
    }

    pub fn statistics(&self) -> &Statistics {
        &self.stats
    }

    /// Whether a session is in progress (Connected).
    pub fn active(&self) -> bool {
        self.active
    }

    /// A Connection was made: start a fresh view of the Device.
    pub fn session_started(&mut self, now: Clock) {
        let stats = std::mem::take(&mut self.stats);
        *self = Self { active: true, last: Some(now), stats, ..Self::default() };
    }

    /// The Connection is gone: stop counting.
    pub fn session_ended(&mut self, now: Clock) {
        self.advance(now);
        self.flush_pending();
        self.active = false;
        self.flow = Flow::Idle;
    }

    pub fn on_device(&mut self, ev: DeviceEvent, now: Clock) {
        self.advance(now);
        match ev {
            DeviceEvent::Posture(p) => {
                if p == RawPosture::Buzzing && self.last_raw != Some(RawPosture::Buzzing) {
                    self.buzz_at = Some(now.mono);
                    self.buzz_count += 1;
                    if self.counting(now.mono) {
                        self.stats.add_buzz(now.local.date());
                    }
                }
                self.last_raw = Some(p);
                let raw = match p {
                    RawPosture::Upright => Counted::Upright,
                    RawPosture::Slouching | RawPosture::Buzzing => Counted::Slouching,
                };
                if self.posture.feed(raw, now.mono) {
                    self.flush_pending();
                }
            }
            DeviceEvent::Angle(a) => {
                self.angle = Some(a);
                if let Some(CalibrationState::Calibrated { threshold, lower, .. }) = self.calibration {
                    let worn = a[0] <= threshold + NOT_WORN_MARGIN && a[0] >= lower;
                    self.worn.feed(worn, now.mono);
                }
            }
            DeviceEvent::Calibration(c) => {
                self.calibration = Some(c);
                if let Flow::Writing { progressed, hold, .. } = &mut self.flow {
                    match c {
                        CalibrationState::Calibrated { .. } if *progressed => {
                            self.flow = Flow::Done { at: now.mono, hold: *hold };
                            self.reminder = false;
                        }
                        CalibrationState::Calibrated { .. } => {}
                        _ => *progressed = true,
                    }
                }
            }
            DeviceEvent::Charging(on) => {
                if self.charging == Some(true) && !on {
                    self.left_charger_at = Some(now.mono);
                    self.reminder = true;
                }
                self.charging = Some(on);
            }
            DeviceEvent::Battery(Battery::Percent(p)) => self.battery = Some(p),
            DeviceEvent::Battery(Battery::Unknown) => {}
            DeviceEvent::Vibration(on) => self.vibration = Some(on),
            DeviceEvent::Delay(secs) => self.delay = Some(secs),
            DeviceEvent::Disconnected => {}
        }
        self.settle(now);
    }

    pub fn tick(&mut self, now: Clock) {
        self.advance(now);
        self.settle(now);
    }

    /// The user pressed Calibrate (or Recalibrate). Available when Connected and off the charger,
    /// including when Not worn, so a bad Calibration can always be fixed.
    pub fn calibrate(&mut self, now: Clock) {
        let busy = matches!(self.flow, Flow::Countdown { .. } | Flow::Writing { .. } | Flow::Done { .. });
        if self.active && !busy && !self.on_charger(now.mono) {
            self.advance(now);
            self.flow = Flow::Countdown { started: now.mono };
        }
    }

    /// The user switched Vibration. Shown at once; reverted if the Device refuses.
    pub fn set_vibration(&mut self, on: bool, now: Clock) {
        if self.active {
            self.advance(now);
            self.vibration_wanted = Some(on);
            self.commands.push(DeviceCommand::SetVibration(on));
        }
    }

    /// The user picked a Vibration delay. Shown at once; reverted if the Device refuses.
    pub fn set_delay(&mut self, seconds: u16, now: Clock) {
        if self.active && crate::protocol::DELAY_CHOICES.contains(&seconds) {
            self.advance(now);
            self.delay_wanted = Some(seconds);
            self.commands.push(DeviceCommand::SetDelay(seconds));
        }
    }

    pub fn dismiss_reminder(&mut self) {
        self.reminder = false;
    }

    /// Commands for the Device, oldest first.
    pub fn take_commands(&mut self) -> Vec<DeviceCommand> {
        std::mem::take(&mut self.commands)
    }

    /// The runtime reports how a command from [`take_commands`](Self::take_commands) went.
    pub fn command_finished(&mut self, cmd: DeviceCommand, ok: bool, now: Clock) {
        self.advance(now);
        match cmd {
            DeviceCommand::Calibrate => {
                if !ok && matches!(self.flow, Flow::Writing { .. }) {
                    self.flow = Flow::Failed { at: now.mono };
                }
            }
            DeviceCommand::SetVibration(on) => {
                if self.vibration_wanted == Some(on) {
                    self.vibration_wanted = None;
                }
                if ok {
                    self.vibration = Some(on);
                } else {
                    self.problem = Some(("Couldn't change Vibration. Try again.", now.mono));
                }
            }
            DeviceCommand::SetDelay(secs) => {
                if self.delay_wanted == Some(secs) {
                    self.delay_wanted = None;
                }
                if ok {
                    self.delay = Some(secs);
                } else {
                    self.problem = Some(("Couldn't change the delay. Try again.", now.mono));
                }
            }
        }
    }

    fn settle(&mut self, now: Clock) {
        self.step_flow(now.mono);
        if self.posture.settle(now.mono) {
            self.flush_pending();
        }
        self.worn.settle(now.mono);
    }

    fn step_flow(&mut self, now: Duration) {
        self.flow = match self.flow {
            Flow::Countdown { started } if now.saturating_sub(started) >= COUNTDOWN => {
                self.commands.push(DeviceCommand::Calibrate);
                Flow::Writing { at: now, progressed: false, hold: self.live_pose() }
            }
            Flow::Writing { at, .. } if now.saturating_sub(at) >= CALIBRATION_TIMEOUT => Flow::Failed { at: now },
            Flow::Done { at, .. } if now.saturating_sub(at) >= DONE_SHOWN => Flow::Idle,
            Flow::Failed { at } if now.saturating_sub(at) >= FAILED_SHOWN => Flow::Idle,
            f => f,
        };
    }

    fn live_pose(&self) -> Pose {
        match (self.angle, self.calibration) {
            (Some(a), Some(CalibrationState::Calibrated { upright, threshold, .. })) => {
                let span = (threshold - upright).max(0.1);
                Pose {
                    lean: ((a[0] - upright) / span).clamp(0.0, LEAN_MAX),
                    tilt: (a[0] - upright).clamp(-8.0, 40.0),
                    over: a[0] > threshold,
                }
            }
            _ => Pose::default(),
        }
    }

    /// The Indicator holds still from the write until "Calibrated" fades: the angle reads garbage.
    fn pose(&self) -> Pose {
        match self.flow {
            Flow::Writing { hold, .. } | Flow::Done { hold, .. } => hold,
            _ => self.live_pose(),
        }
    }

    fn calibrated(&self) -> bool {
        matches!(self.calibration, Some(CalibrationState::Calibrated { .. }))
    }

    fn on_charger(&self, now: Duration) -> bool {
        self.charging == Some(true)
            || (!self.calibrated()
                && self.left_charger_at.is_some_and(|t| now.saturating_sub(t) < OFF_CHARGER_GRACE))
    }

    fn worn(&self) -> bool {
        self.worn.shown != Some(false)
    }

    /// Statistics count only while Connected, calibrated, off the charger, worn and not calibrating.
    fn counting(&self, now: Duration) -> bool {
        self.active
            && self.calibrated()
            && !self.on_charger(now)
            && self.worn()
            && !matches!(self.flow, Flow::Writing { .. } | Flow::Done { .. })
    }

    /// Credit the time since the last step to whatever was being counted during it.
    fn advance(&mut self, now: Clock) {
        let Some(last) = self.last.replace(now) else { return };
        let secs = now.mono.saturating_sub(last.mono).as_secs_f64();
        if secs <= 0.0 || !self.counting(last.mono) {
            return;
        }
        let Some(shown) = self.posture.shown else { return };
        if self.posture.pending() {
            self.pending.push((now.local, secs));
        } else {
            self.stats.credit(shown, now.local, secs);
        }
    }

    /// Give pending time to the Posture now shown.
    fn flush_pending(&mut self) {
        let Some(to) = self.posture.shown else { return };
        for (end, secs) in self.pending.drain(..) {
            self.stats.credit(to, end, secs);
        }
    }

    pub fn snapshot(&self, now: Clock) -> Snapshot {
        let calibration = match self.flow {
            Flow::Idle => CalibrationStep::Idle,
            Flow::Countdown { started } => {
                let gone = now.mono.saturating_sub(started).as_secs() as u8;
                CalibrationStep::Countdown(3u8.saturating_sub(gone).max(1))
            }
            Flow::Writing { .. } => CalibrationStep::Calibrating,
            Flow::Done { .. } => CalibrationStep::Done,
            Flow::Failed { .. } => CalibrationStep::Failed,
        };
        let in_flow = matches!(
            calibration,
            CalibrationStep::Countdown(_) | CalibrationStep::Calibrating | CalibrationStep::Done
        );
        let mode = if in_flow {
            Mode::Calibrating
        } else if self.on_charger(now.mono) {
            Mode::Charging
        } else if matches!(self.calibration, Some(CalibrationState::NotCalibrated)) {
            Mode::NotCalibrated
        } else if !self.worn() {
            Mode::NotWorn
        } else {
            match self.posture.shown {
                None => Mode::Waiting,
                Some(Counted::Upright) => Mode::Upright,
                Some(Counted::Slouching) => Mode::Slouching,
            }
        };
        let pose = self.pose();
        let vibration = self.vibration_wanted.or(self.vibration);
        let delay = self.delay_wanted.or(self.delay);
        let buzzing = self.buzz_at.is_some_and(|t| now.mono.saturating_sub(t) < BUZZ_SHOWN);
        let buzz_in = match (mode, vibration, delay, self.posture.raw) {
            (Mode::Slouching, Some(true), Some(delay), Some((Counted::Slouching, began))) if !buzzing => {
                let left = Duration::from_secs(delay.into()).saturating_sub(now.mono.saturating_sub(began));
                (!left.is_zero()).then(|| left.as_secs_f64().ceil() as u32)
            }
            _ => None,
        };
        Snapshot {
            mode,
            calibration,
            recalibrate_reminder: self.reminder,
            lean: pose.lean,
            tilt: pose.tilt,
            over_threshold: pose.over,
            held: now.mono.saturating_sub(self.posture.since),
            buzz_in,
            buzzing,
            buzz_count: self.buzz_count,
            battery: self.battery,
            vibration,
            delay,
            problem: self
                .problem
                .filter(|(_, at)| now.mono.saturating_sub(*at) < PROBLEM_SHOWN)
                .map(|(p, _)| p.to_string()),
        }
    }
}
