//! The view state (spec §3, §7): one serialisable object with everything the puck, tray and flyout
//! show, texts included. The UI only renders it.

use std::time::Duration;

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use crate::connection::ConnState;
use crate::posture::{CalibrationStep, Mode, Snapshot, LEAN_MAX};
use crate::statistics::{DayRecord, Statistics};
use crate::store::Settings;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewState {
    /// notConnected | notFound | searching | picking | looking | connecting | reconnecting | connected
    pub conn: &'static str,
    /// What the Indicator shows: off | looking | pending | upright | slouching | notWorn | charging |
    /// calibrating | notCalibrated
    pub mode: &'static str,
    pub title: String,
    pub detail: String,
    /// The puck label's second line (may be "Recalibrate?").
    pub puck_detail: String,
    pub puck_visible: bool,
    pub tray_tooltip: String,
    /// How much of the proximity ring is filled, 0..1 of the circle: lean progress on the raw angle.
    pub ring_fill: f32,
    /// Where on the ring (0..1 of the circle) the Slouching threshold's tick sits.
    pub ring_mark: f32,
    /// Torso lean of the figure, degrees.
    pub tilt: f32,
    pub over_threshold: bool,
    pub show_ring: bool,
    pub battery: Option<u8>,
    pub charging: bool,
    pub calibration: CalibrationView,
    pub reminder: bool,
    pub vibration: Option<bool>,
    pub delay: Option<u16>,
    pub vibration_note: String,
    pub buzzing: bool,
    pub buzz_count: u32,
    pub stats: StatsView,
    pub candidates: Vec<Candidate>,
    pub settings: SettingsView,
    /// The single action offered while not Connected: connect | stopLooking | cancel | none
    pub action: &'static str,
    /// Its button text: "Connect", "Try again", "Stop looking", "Cancel"; empty for none.
    pub action_label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationView {
    /// idle | countdown | calibrating | done | failed
    pub step: &'static str,
    pub count: u8,
    pub label: String,
    pub hint: String,
    /// Filled blue "Calibrate" when not calibrated, grey "Recalibrate" otherwise.
    pub primary: bool,
    pub enabled: bool,
    /// The flow is running (countdown, Calibrating, Calibrated): the button shows its progress.
    pub busy: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsView {
    pub empty: bool,
    pub upright_pct: u8,
    pub upright: String,
    pub slouch: String,
    /// The ratio bar: today's time split into Upright and Slouching, as fractions.
    pub upright_share: f64,
    pub slouch_share: f64,
    pub buzzes: String,
    pub week: Vec<WeekDay>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WeekDay {
    pub letter: &'static str,
    /// The bar in words, for screen readers: "Today: upright 3 h 5 min, slouching 40 min".
    pub summary: String,
    /// The bar's height, as a fraction of the chart's (see `CHART_SPAN`).
    pub height: f64,
    /// How the bar splits into Upright (below) and Slouching (above), as fractions of it.
    pub upright_share: f64,
    pub slouch_share: f64,
    /// Nothing recorded that day: the chart shows a stub instead of a bar.
    pub empty: bool,
    pub today: bool,
}

/// The week chart's full height: a working day, or the week's busiest day if that was longer, so
/// a bar never runs off the chart and a short day looks short.
const CHART_SPAN: f64 = 8.0 * 3600.0;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub id: String,
    pub name: String,
    /// 1–3 signal bars.
    pub bars: u8,
    /// The bars in words, for screen readers: "Strong signal", "Fair signal", "Weak signal".
    pub signal: &'static str,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub start_with_windows: bool,
    pub connect_automatically: bool,
    pub indicator_shown: bool,
    pub has_remembered_device: bool,
}

/// "12 min", "1 h 5 min".
pub fn duration_words(d: Duration) -> String {
    let m = d.as_secs() / 60;
    match (m / 60, m % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// "0:23", "12:05".
pub fn duration_clock(d: Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

fn held_upright(d: Duration) -> String {
    if d < Duration::from_secs(60) {
        "Just now".into()
    } else {
        format!("For {}", duration_words(d))
    }
}

pub fn build(conn: &ConnState, snap: Option<&Snapshot>, stats: &Statistics, settings: &Settings, today: NaiveDate) -> ViewState {
    let s = |t: &str| t.to_string();
    let snap = match conn {
        ConnState::Connected(_) => snap,
        _ => None,
    };

    // The one action offered while not Connected, and its button text.
    let (conn_name, action, action_label) = match conn {
        ConnState::NotConnected { not_found: false } => ("notConnected", "connect", "Connect"),
        ConnState::NotConnected { not_found: true } => ("notFound", "connect", "Try again"),
        ConnState::Searching => ("searching", "cancel", "Cancel"),
        ConnState::Picking(_) => ("picking", "cancel", "Cancel"),
        ConnState::Looking => ("looking", "stopLooking", "Stop looking"),
        ConnState::Connecting(_) => ("connecting", "cancel", "Cancel"),
        ConnState::Reconnecting(_) => ("reconnecting", "cancel", "Cancel"),
        ConnState::Connected(_) => ("connected", "none", ""),
    };

    let (mode, title, mut detail) = match (conn, snap) {
        (ConnState::NotConnected { not_found: false }, _) => ("off", s("Not connected"), s("Connect to see your posture here.")),
        (ConnState::NotConnected { not_found: true }, _) => (
            "off",
            s("Not found"),
            s("Your Upright GO 2 may be connected to the phone app. Close the app and try again."),
        ),
        (ConnState::Searching, _) => ("pending", s("Connecting…"), s("Looking for your Upright GO 2.")),
        // Waiting on the user, not on the radio: no spinner.
        (ConnState::Picking(found), _) => (
            "off",
            s("Choose your GO 2"),
            format!("{} GO 2s are in range. Pick the one you wear.", found.len()),
        ),
        (ConnState::Looking, _) => ("looking", s("Looking for your GO 2"), s("It connects as soon as your GO 2 is free.")),
        (ConnState::Connecting(_), _) => ("pending", s("Connecting…"), s("Looking for your Upright GO 2.")),
        (ConnState::Reconnecting(_), _) => ("pending", s("Reconnecting…"), s("The connection dropped. Trying again.")),
        (ConnState::Connected(_), None) => ("pending", s("Connecting…"), s("Reading your GO 2.")),
        (ConnState::Connected(_), Some(p)) => match p.mode {
            Mode::Waiting => ("pending", s("Connecting…"), s("Reading your GO 2.")),
            Mode::Upright => ("upright", s("Upright"), held_upright(p.held)),
            Mode::Slouching => {
                let detail = if p.buzzing {
                    s("Buzzing")
                } else if let Some(n) = p.buzz_in {
                    format!("Buzz in {n} s")
                } else {
                    format!("For {}", duration_clock(p.held))
                };
                ("slouching", s("Slouching"), detail)
            }
            Mode::NotWorn => ("notWorn", s("Not worn"), s("Put your GO 2 on to track posture.")),
            Mode::Charging => (
                "charging",
                s("Charging"),
                match p.battery {
                    Some(b) => format!("Battery at {b}%. Posture pauses while on the charger."),
                    None => s("Posture pauses while on the charger."),
                },
            ),
            Mode::NotCalibrated => ("notCalibrated", s("Not calibrated"), s("Sit upright, then calibrate.")),
            Mode::Calibrating => match p.calibration {
                CalibrationStep::Done => ("calibrating", s("Calibrated"), s("This is your new upright.")),
                CalibrationStep::Calibrating => ("calibrating", s("Calibrating…"), s("Hold still in your upright posture.")),
                _ => ("calibrating", s("Sit upright"), s("Hold still in your upright posture.")),
            },
        },
    };

    if let Some(p) = snap {
        if p.calibration == CalibrationStep::Failed {
            detail = s("Calibration didn't finish. Try again.");
        }
        if let Some(problem) = &p.problem {
            detail = problem.clone();
        }
    }

    let calibration = calibration_view(snap);
    // Offered only when Calibrate would work: not mid-flow, not on the charger.
    let reminder = snap.is_some_and(|p| p.recalibrate_reminder) && calibration.enabled;
    let puck_detail = if reminder && matches!(mode, "upright" | "notWorn") { s("Recalibrate?") } else { detail.clone() };

    let vibration = snap.and_then(|p| p.vibration);
    let delay = snap.and_then(|p| p.delay);
    let vibration_note = match (vibration, delay) {
        (Some(false), _) => s("Tracking only, no buzz"),
        (_, Some(d)) => format!("Buzzes after {d} s of slouching"),
        _ => s("Buzzes when you slouch"),
    };

    let candidates = match conn {
        ConnState::Picking(found) => found
            .iter()
            .map(|a| {
                let (bars, signal) = match a.rssi {
                    Some(r) if r >= -65 => (3, "Strong signal"),
                    Some(r) if r >= -80 => (2, "Fair signal"),
                    _ => (1, "Weak signal"),
                };
                Candidate { id: a.id.0.clone(), name: a.name.clone(), bars, signal }
            })
            .collect(),
        _ => vec![],
    };

    let connected_live = snap.is_some();
    ViewState {
        conn: conn_name,
        mode,
        tray_tooltip: format!("Desk Upright: {title}"),
        title,
        detail,
        puck_detail,
        // First connect happens in the flyout; the puck appears once a GO 2 is chosen.
        puck_visible: settings.indicator_shown
            && !matches!(conn, ConnState::NotConnected { .. } | ConnState::Searching | ConnState::Picking(_)),
        ring_fill: snap.map_or(0.0, |p| p.lean / LEAN_MAX),
        ring_mark: 1.0 / LEAN_MAX,
        tilt: if matches!(mode, "upright" | "slouching" | "notCalibrated") { snap.map_or(0.0, |p| p.tilt) } else { 0.0 },
        over_threshold: snap.is_some_and(|p| p.over_threshold),
        show_ring: matches!(mode, "upright" | "slouching"),
        battery: if connected_live { snap.and_then(|p| p.battery) } else { None },
        charging: mode == "charging",
        calibration,
        reminder,
        vibration,
        delay,
        vibration_note,
        buzzing: snap.is_some_and(|p| p.buzzing),
        buzz_count: snap.map_or(0, |p| p.buzz_count),
        stats: stats_view(stats, today),
        candidates,
        settings: SettingsView {
            start_with_windows: settings.start_with_windows,
            connect_automatically: settings.connect_automatically,
            indicator_shown: settings.indicator_shown,
            has_remembered_device: settings.remembered_device.is_some(),
        },
        action,
        action_label: s(action_label),
    }
}

fn calibration_view(snap: Option<&Snapshot>) -> CalibrationView {
    let Some(p) = snap else {
        return CalibrationView {
            step: "idle",
            count: 0,
            label: "Calibrate".into(),
            hint: String::new(),
            primary: false,
            enabled: false,
            busy: false,
        };
    };
    let calibrated = !matches!(p.mode, Mode::NotCalibrated);
    let (step, count, label) = match p.calibration {
        CalibrationStep::Countdown(n) => ("countdown", n, format!("Sit upright… {n}")),
        CalibrationStep::Calibrating => ("calibrating", 0, "Calibrating…".into()),
        CalibrationStep::Done => ("done", 0, "✓  Calibrated".into()),
        CalibrationStep::Failed => ("failed", 0, "Try again".into()),
        CalibrationStep::Idle => ("idle", 0, if calibrated { "Recalibrate".into() } else { "Calibrate".into() }),
    };
    let busy = matches!(step, "countdown" | "calibrating" | "done");
    let hint = if busy {
        "Keep your upright posture until it finishes."
    } else if matches!(p.mode, Mode::Charging) {
        "Take your GO 2 off the charger to calibrate."
    } else if calibrated {
        "Recalibrate whenever upright feels off, or after putting your GO 2 back on."
    } else {
        "Sit comfortably upright, the way you work, then press Calibrate."
    };
    CalibrationView {
        step,
        count,
        label,
        hint: hint.into(),
        primary: !calibrated && !busy,
        enabled: !busy && !matches!(p.mode, Mode::Charging | Mode::Waiting),
        busy,
    }
}

fn stats_view(stats: &Statistics, today: NaiveDate) -> StatsView {
    let day = stats.day(today);
    let (upright_share, slouch_share) = day.shares();
    // Rounded, but never to 100% when there was slouching, nor to 0% when there was upright time.
    let (least, most) = (u8::from(day.upright_s > 0.0), 100 - u8::from(day.slouch_s > 0.0));
    let pct = ((upright_share * 100.0).round() as u8).clamp(least, most);
    let buzzes = match day.buzzes {
        0 => "No buzzes".to_string(),
        1 => "Buzzed once".to_string(),
        n => format!("Buzzed {n} times"),
    };
    const LETTERS: [&str; 7] = ["M", "T", "W", "T", "F", "S", "S"];
    let days = stats.week(today);
    let span = days.iter().map(DayRecord::total_s).fold(CHART_SPAN, f64::max);
    let week = days
        .into_iter()
        .map(|r| {
            let (upright_share, slouch_share) = r.shares();
            let name = if r.date == today { "Today".to_string() } else { r.date.format("%A").to_string() };
            WeekDay {
                letter: LETTERS[r.date.weekday().num_days_from_monday() as usize],
                summary: if recorded(&r) {
                    format!("{name}: upright {}, slouching {}", time_held(r.upright_s), time_held(r.slouch_s))
                } else {
                    format!("{name}: nothing recorded")
                },
                height: r.total_s() / span,
                upright_share,
                slouch_share,
                empty: !recorded(&r),
                today: r.date == today,
            }
        })
        .collect();
    StatsView {
        empty: !recorded(&day),
        upright_pct: pct,
        upright: time_held(day.upright_s),
        slouch: time_held(day.slouch_s),
        upright_share,
        slouch_share,
        buzzes,
        week,
    }
}

/// Less than a second on a day is nothing recorded.
fn recorded(day: &DayRecord) -> bool {
    day.total_s() >= 1.0
}

/// A day's time in a posture: "3 h 5 min", "<1 min" for some but under a minute, "0 min" for none.
fn time_held(secs: f64) -> String {
    if (1.0..60.0).contains(&secs) {
        "<1 min".into()
    } else {
        duration_words(Duration::from_secs_f64(secs))
    }
}
