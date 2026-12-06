//! The tray icon (spec §7.3): a dot in the state colour, drawn at runtime, with a tooltip, a
//! left-click that toggles the flyout, and a menu: Hide/Show floating indicator, Open, the one
//! Connection action that fits the state, and Quit.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use desk_upright_core::runtime::Intent;
use desk_upright_core::view::ViewState;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::{flyout, simulator, Intents};

const UPRIGHT: [u8; 3] = [0x07, 0xCB, 0x79];
const SLOUCHING: [u8; 3] = [0xF1, 0x66, 0x58];
const CHARGING: [u8; 3] = [0xF0, 0xA1, 0x33];
const CALIBRATING: [u8; 3] = [0x0A, 0x7C, 0xFF];
const NEUTRAL: [u8; 3] = [0x8E, 0x8E, 0x93];

/// The dot is 14 of the tray's 16 logical pixels; the ring of a hollow dot is 1.75 of them.
const DOT: f32 = 14.0 / 16.0;
const RING: f32 = 1.75 / 16.0;
/// One breath, as in the prototype.
const BREATH: f32 = 1.4;
const BREATH_FRAME: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug, PartialEq)]
struct DotStyle {
    color: [u8; 3],
    hollow: bool,
    breathing: bool,
}

impl DotStyle {
    fn for_mode(mode: &str) -> Self {
        let (color, hollow, breathing) = match mode {
            "upright" => (UPRIGHT, false, false),
            "slouching" => (SLOUCHING, false, false),
            "charging" => (CHARGING, false, false),
            "calibrating" => (CALIBRATING, false, false),
            "notWorn" => (NEUTRAL, false, false),
            "looking" | "pending" => (NEUTRAL, true, true),
            // off (Not connected, Not found) and notCalibrated
            _ => (NEUTRAL, true, false),
        };
        Self { color, hollow, breathing }
    }
}

/// Draw the dot, anti-aliased, into a square `size` × `size` RGBA image.
fn render(style: DotStyle, alpha: f32, size: u32) -> Image<'static> {
    let s = size as f32;
    let outer = s * DOT / 2.0;
    let inner = outer - s * RING;
    let c = s / 2.0;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let d = ((x as f32 + 0.5 - c).powi(2) + (y as f32 + 0.5 - c).powi(2)).sqrt();
            let mut cover = (outer - d + 0.5).clamp(0.0, 1.0);
            if style.hollow {
                cover *= (d - inner + 0.5).clamp(0.0, 1.0);
            }
            let [r, g, b] = style.color;
            rgba.extend_from_slice(&[r, g, b, (cover * alpha * 255.0).round() as u8]);
        }
    }
    Image::new_owned(rgba, size, size)
}

/// The Connection item in the menu, from the action the core offers while not Connected
/// (`view.action`); while Connected the core offers none, and the menu offers Disconnect.
fn connection_item(action: &str) -> (&'static str, Intent) {
    match action {
        "connect" => ("Connect", Intent::Connect),
        "stopLooking" => ("Stop looking", Intent::StopLooking),
        "cancel" => ("Cancel", Intent::Cancel),
        _ => ("Disconnect", Intent::Disconnect),
    }
}

fn indicator_label(shown: bool) -> &'static str {
    if shown {
        "Hide floating indicator"
    } else {
        "Show floating indicator"
    }
}

/// What the tray currently shows, so unchanged views don't touch it.
#[derive(Default)]
struct Applied {
    style: Option<DotStyle>,
    tooltip: String,
    action: String,
    indicator_shown: Option<bool>,
}

pub struct Tray {
    icon: TrayIcon,
    indicator_item: MenuItem<tauri::Wry>,
    /// The floating indicator is shown, per the settings; the menu item flips it.
    indicator_shown: AtomicBool,
    conn_item: MenuItem<tauri::Wry>,
    conn_intent: Mutex<Intent>,
    applied: Mutex<Applied>,
    /// Shared with the breathing thread.
    style: Arc<Mutex<DotStyle>>,
    breathing: Arc<AtomicBool>,
    size: u32,
}

impl Tray {
    /// With `with_simulator`, the menu also offers the simulator control window.
    pub fn build(app: &AppHandle, with_simulator: bool) -> tauri::Result<Arc<Self>> {
        let indicator_item = MenuItem::with_id(app, "indicator", indicator_label(true), true, None::<&str>)?;
        let open = MenuItem::with_id(app, "open", "Open Desk Upright", true, None::<&str>)?;
        let conn_item = MenuItem::with_id(app, "conn", "Connect", true, None::<&str>)?;
        let quit = MenuItem::with_id(app, "quit", "Quit Desk Upright", true, None::<&str>)?;
        let menu = Menu::with_items(app, &[&indicator_item, &open, &conn_item, &PredefinedMenuItem::separator(app)?, &quit])?;
        if with_simulator {
            let sim = MenuItem::with_id(app, "simulator", "Show Simulator", true, None::<&str>)?;
            menu.insert_items(&[&sim, &PredefinedMenuItem::separator(app)?], 0)?;
        }

        // Draw at the size the tray shows, so the dot stays crisp at any display scale.
        let scale = app.primary_monitor().ok().flatten().map_or(2.0, |m| m.scale_factor());
        let size = ((16.0 * scale).round() as u32).max(16);
        let style = DotStyle::for_mode("off");

        let icon = TrayIconBuilder::with_id("main")
            .icon(render(style, 1.0, size))
            .tooltip("Desk Upright")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_tray_icon_event(|icon, event| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } = event {
                    flyout::toggle(icon.app_handle(), Some(rect));
                }
            })
            .on_menu_event(|app, event| {
                let tray = app.state::<Arc<Tray>>();
                let intent = match event.id().as_ref() {
                    "indicator" => Intent::SetIndicatorShown(!tray.indicator_shown.load(Ordering::Relaxed)),
                    "open" => {
                        flyout::show(app, None);
                        return;
                    }
                    "simulator" => {
                        simulator::show(app);
                        return;
                    }
                    "conn" => tray.conn_intent.lock().unwrap().clone(),
                    "quit" => Intent::Quit,
                    _ => return,
                };
                app.state::<Intents>().0.send(intent);
            })
            .build(app)?;

        let tray = Arc::new(Self {
            icon,
            indicator_item,
            indicator_shown: AtomicBool::new(true),
            conn_item,
            conn_intent: Mutex::new(Intent::Connect),
            applied: Mutex::new(Applied::default()),
            style: Arc::new(Mutex::new(style)),
            breathing: Arc::new(AtomicBool::new(false)),
            size,
        });
        tray.spawn_breathing();
        Ok(tray)
    }

    /// Where the tray icon is on screen, for placing the flyout when it wasn't opened by a click.
    pub fn rect(&self) -> Option<tauri::Rect> {
        self.icon.rect().ok().flatten()
    }

    /// Follow the view state. Called up to 30 times a second; touches the tray only on change.
    pub fn update(&self, v: &ViewState) {
        let style = DotStyle::for_mode(v.mode);
        let mut applied = self.applied.lock().unwrap();
        if applied.style != Some(style) {
            applied.style = Some(style);
            // Hold the lock while drawing so a breathing frame can't land after the steady dot.
            let mut current = self.style.lock().unwrap();
            *current = style;
            self.breathing.store(style.breathing, Ordering::Relaxed);
            if !style.breathing {
                let _ = self.icon.set_icon(Some(render(style, 1.0, self.size)));
            }
        }
        if applied.tooltip != v.tray_tooltip {
            applied.tooltip = v.tray_tooltip.clone();
            let _ = self.icon.set_tooltip(Some(&v.tray_tooltip));
        }
        let shown = v.settings.indicator_shown;
        if applied.indicator_shown != Some(shown) {
            applied.indicator_shown = Some(shown);
            self.indicator_shown.store(shown, Ordering::Relaxed);
            let _ = self.indicator_item.set_text(indicator_label(shown));
        }
        if applied.action != v.action {
            applied.action = v.action.to_string();
            let (label, intent) = connection_item(v.action);
            let _ = self.conn_item.set_text(label);
            *self.conn_intent.lock().unwrap() = intent;
        }
    }

    /// Breathing is an alpha cycle redrawn at 20 fps, only while a breathing state is shown. With
    /// Windows' animation effects off, the dot holds still.
    fn spawn_breathing(&self) {
        let (icon, style, breathing, size) = (self.icon.clone(), self.style.clone(), self.breathing.clone(), self.size);
        thread::spawn(move || {
            let start = Instant::now();
            let mut drawn: Option<(DotStyle, f32)> = None;
            loop {
                if !breathing.load(Ordering::Relaxed) {
                    drawn = None;
                    thread::sleep(Duration::from_millis(100));
                    continue;
                }
                let t = start.elapsed().as_secs_f32();
                let alpha = if reduced_motion() { 1.0 } else { 0.675 + 0.325 * (t / BREATH * std::f32::consts::TAU).cos() };
                let s = style.lock().unwrap();
                if s.breathing && drawn != Some((*s, alpha)) {
                    let _ = icon.set_icon(Some(render(*s, alpha, size)));
                    drawn = Some((*s, alpha));
                }
                drop(s);
                thread::sleep(BREATH_FRAME);
            }
        });
    }
}

/// Windows' "Animation effects" setting is off.
#[cfg(windows)]
fn reduced_motion() -> bool {
    use windows::core::BOOL;
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};

    let mut on = BOOL(1);
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL to the pointer we pass.
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut BOOL as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    ok.is_ok() && !on.as_bool()
}

#[cfg(not(windows))]
fn reduced_motion() -> bool {
    false
}
