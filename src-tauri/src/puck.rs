//! The puck (spec §7.1, #11): the floating Indicator. A fixed-size, transparent, frameless window
//! that never resizes and never takes focus; the disc, its shadow and the slide-out label (#15) are
//! all CSS. Outside the visible shape the window is click-through: a poll of the global cursor
//! hit-tests the shape and toggles cursor-event ignoring, and tells the page when the pointer
//! enters or leaves. A press drags the puck at once; a press that didn't move it is a click,
//! which toggles the flyout.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use desk_upright_core::runtime::Intent;
use desk_upright_core::view::ViewState;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use crate::{flyout, Intents};

pub const LABEL: &str = "puck";
/// How often the cursor is hit-tested against the shape.
const POLL: Duration = Duration::from_millis(30);

/// The window, in logical pixels: room for the expanded pill plus its shadow.
const WIDTH: f64 = 280.0;
const HEIGHT: f64 = 80.0;
/// The puck's diameter, ring included. It sits `INSET` from the window's right edge, centred
/// vertically.
const DISC: f64 = 56.0;
const INSET: f64 = 12.0;
/// The disc's centre, relative to the window.
const DISC_CENTRE: (f64, f64) = (WIDTH - INSET - DISC / 2.0, HEIGHT / 2.0);

/// Is the point (logical pixels, relative to the window) over the visible shape: the disc, or
/// while the label is out the pill of width `pill` that grows out of it to the left?
fn over_shape(x: f64, y: f64, expanded: bool, pill: f64) -> bool {
    // A stadium: every point within r of the segment between the centres of its two round ends.
    let r = DISC / 2.0;
    let width = if expanded { pill.max(DISC) } else { DISC };
    let (right, cy) = DISC_CENTRE;
    let left = right - (width - DISC);
    let dx = x - x.clamp(left, right);
    dx.powi(2) + (y - cy).powi(2) <= r * r
}

/// Below this many logical pixels of travel, a press on the puck was a click, not a drag.
const CLICK_SLOP: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Release {
    Click,
    Moved,
}

/// What a press turned out to be, from the window's position (physical pixels) when the button
/// went down and when it came back up.
fn released(at_press: (i32, i32), at_release: (i32, i32), scale: f64) -> Release {
    let dx = (at_release.0 - at_press.0) as f64;
    let dy = (at_release.1 - at_press.1) as f64;
    if dx.hypot(dy) / scale < CLICK_SLOP {
        Release::Click
    } else {
        Release::Moved
    }
}

pub struct Puck {
    /// The width of the pill (logical pixels) while expanded, as the page reports it.
    pill_width: Mutex<f64>,
    /// The Device just buzzed: the label is out without the pointer, and takes clicks.
    buzzing: AtomicBool,
    /// The window's position when the button went down on the puck, while it's held.
    press: Mutex<Option<(i32, i32)>>,
    /// Whether the window is shown, as last applied.
    shown: AtomicBool,
    /// The window that last had focus, other than the puck and the flyout: where focus goes
    /// back to if the puck ever gets it.
    previous_foreground: AtomicIsize,
}

impl Puck {
    pub fn new() -> Self {
        Self {
            pill_width: Mutex::new(DISC),
            buzzing: AtomicBool::new(false),
            press: Mutex::new(None),
            shown: AtomicBool::new(false),
            previous_foreground: AtomicIsize::new(0),
        }
    }
}

/// Build the window, hidden, at `saved` (physical pixels) if that still puts the disc on a
/// screen, otherwise top-right of the primary work area.
pub fn build(app: &AppHandle, saved: Option<(f64, f64)>) -> tauri::Result<()> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("puck.html".into()))
        .title("Desk Upright")
        .inner_size(WIDTH, HEIGHT)
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focusable(false)
        .focused(false)
        .visible(false)
        .build()?;
    native::set_click_through(&window, true);
    if let Some(at) = saved.filter(|&p| on_screen(app, p)).or_else(|| default_position(app)) {
        window.set_position(PhysicalPosition::new(at.0.round() as i32, at.1.round() as i32))?;
    }
    let handle = app.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::CloseRequested { api, .. } => api.prevent_close(),
        // WS_EX_NOACTIVATE keeps clicks from activating the puck while another app is in front.
        // While this app is (the flyout is open), the webview still grabs focus on mouse-down;
        // hand it straight back, as closing the flyout would.
        WindowEvent::Focused(true) => native::activate(handle.state::<Puck>().previous_foreground.load(Ordering::Relaxed)),
        _ => {}
    });
    spawn_poll(app.clone(), window);
    Ok(())
}

/// Top-right of the primary work area: the disc `INSET` from its top and right edges.
fn default_position(app: &AppHandle) -> Option<(f64, f64)> {
    let monitor = app.primary_monitor().ok().flatten()?;
    let work = monitor.work_area();
    let x = work.position.x as f64 + work.size.width as f64 - WIDTH * monitor.scale_factor();
    Some((x, work.position.y as f64))
}

/// Would the disc of a window at `at` (physical pixels) sit on some monitor? Monitors come and
/// go between launches. The whole monitor counts, taskbar included: the puck may sit over it.
fn on_screen(app: &AppHandle, at: (f64, f64)) -> bool {
    app.available_monitors().unwrap_or_default().iter().any(|m| {
        let s = m.scale_factor();
        let (cx, cy) = (at.0 + DISC_CENTRE.0 * s, at.1 + DISC_CENTRE.1 * s);
        let (x, y) = (m.position().x as f64, m.position().y as f64);
        cx >= x && cx < x + m.size().width as f64 && cy >= y && cy < y + m.size().height as f64
    })
}

/// Follow the view state: shown unless Not connected or hidden from the tray.
pub fn follow(app: &AppHandle, view: &ViewState) {
    let puck = app.state::<Puck>();
    puck.buzzing.store(view.buzzing, Ordering::Relaxed);
    if puck.shown.swap(view.puck_visible, Ordering::Relaxed) == view.puck_visible {
        return;
    }
    if let Some(window) = app.get_webview_window(LABEL) {
        native::set_shown(&window, view.puck_visible);
    }
}

/// The button went down on the puck: start dragging straight away, so the puck can be dragged
/// anywhere without the pointer outrunning the shape. The poll decides, at release, whether it
/// was a click.
#[tauri::command]
pub fn puck_press(window: WebviewWindow, puck: State<Puck>) {
    if let Ok(p) = window.outer_position() {
        *puck.press.lock().unwrap() = Some((p.x, p.y));
    }
    let _ = window.start_dragging();
}

/// The page measured the pill's expanded width (logical pixels).
#[tauri::command]
pub fn set_puck_pill_width(width: f64, puck: State<Puck>) {
    *puck.pill_width.lock().unwrap() = width.clamp(DISC, WIDTH - 2.0 * INSET);
}

fn spawn_poll(app: AppHandle, window: WebviewWindow) {
    thread::spawn(move || {
        let mut hover = false;
        // Focus never goes back to these: the puck itself, or the flyout it may be closing.
        let not_previous = [Some(&window), app.get_webview_window(flyout::LABEL).as_ref()].map(|w| w.map_or(0, native::id));
        loop {
            thread::sleep(POLL);
            let puck = app.state::<Puck>();
            let front = native::foreground();
            if front != 0 && !not_previous.contains(&front) {
                puck.previous_foreground.store(front, Ordering::Relaxed);
            }
            let pressed = *puck.press.lock().unwrap();
            if let Some(at_press) = pressed {
                if native::primary_button_down() {
                    continue;
                }
                *puck.press.lock().unwrap() = None;
                if let (Ok(p), Ok(s)) = (window.outer_position(), window.scale_factor()) {
                    match released(at_press, (p.x, p.y), s) {
                        Release::Click => flyout::toggle(&app, None),
                        Release::Moved => app.state::<Intents>().0.send(Intent::SetPuckPosition((p.x as f64, p.y as f64))),
                    }
                }
            }
            let expanded = hover || puck.buzzing.load(Ordering::Relaxed);
            let over = puck.shown.load(Ordering::Relaxed)
                && match (window.cursor_position(), window.outer_position(), window.scale_factor()) {
                    (Ok(c), Ok(p), Ok(s)) => {
                        over_shape((c.x - p.x as f64) / s, (c.y - p.y as f64) / s, expanded, *puck.pill_width.lock().unwrap())
                    }
                    _ => false,
                };
            if over != hover {
                hover = over;
                native::set_click_through(&window, !over);
                let _ = window.emit_to(LABEL, "puck-hover", over);
            }
        }
    });
}

/// Showing and click-through go straight to Win32. tao re-shows a window with `SW_SHOW` (which
/// activates it) on every show and on every style change, cursor-ignoring included; the puck must
/// never take focus. So after it is built, nothing here touches tao's window flags.
#[cfg(windows)]
mod native {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use tauri::WebviewWindow;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetSystemMetrics, GetWindowLongW, IsWindowVisible, SetForegroundWindow, SetWindowLongW, ShowWindow,
        GWL_EXSTYLE, SM_SWAPBUTTON, SW_HIDE, SW_SHOWNOACTIVATE, WS_EX_LAYERED, WS_EX_TRANSPARENT,
    };

    fn hwnd(window: &WebviewWindow) -> Option<HWND> {
        match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut core::ffi::c_void)),
            _ => None,
        }
    }

    /// A window's identity, comparable with [`foreground`]; 0 for none.
    pub fn id(window: &WebviewWindow) -> isize {
        hwnd(window).map_or(0, |h| h.0 as isize)
    }

    pub fn foreground() -> isize {
        // SAFETY: a plain query.
        unsafe { GetForegroundWindow() }.0 as isize
    }

    /// Bring a window to the front, if it's still there. Only takes effect while this app is in
    /// front, which is exactly when it's needed.
    pub fn activate(id: isize) {
        let h = HWND(id as *mut core::ffi::c_void);
        // SAFETY: Win32 checks the handle; a stale one just fails.
        if id != 0 && unsafe { IsWindowVisible(h) }.as_bool() {
            let _ = unsafe { SetForegroundWindow(h) };
        }
    }

    /// Style and visibility changes run on the UI thread, in order with tao's own.
    fn on_ui_thread(window: &WebviewWindow, f: impl FnOnce(HWND) + Send + 'static) {
        let Some(h) = hwnd(window) else { return };
        let h = h.0 as isize;
        let _ = window.run_on_main_thread(move || f(HWND(h as *mut core::ffi::c_void)));
    }

    pub fn set_shown(window: &WebviewWindow, shown: bool) {
        on_ui_thread(window, move |h| {
            // SAFETY: the handle belongs to a live window owned by this process.
            let _ = unsafe { ShowWindow(h, if shown { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
        });
    }

    /// A layered window with `WS_EX_TRANSPARENT` lets every click through. Only the transparent
    /// bit is toggled; the layered one stays, so the composition never changes.
    pub fn set_click_through(window: &WebviewWindow, through: bool) {
        on_ui_thread(window, move |h| {
            // SAFETY: as above; reading and writing the extended style has no other preconditions.
            unsafe {
                let style = GetWindowLongW(h, GWL_EXSTYLE) as u32 | WS_EX_LAYERED.0;
                let style = if through { style | WS_EX_TRANSPARENT.0 } else { style & !WS_EX_TRANSPARENT.0 };
                SetWindowLongW(h, GWL_EXSTYLE, style as i32);
            }
        });
    }

    /// The primary mouse button is held. `GetAsyncKeyState` reads the physical buttons, so
    /// follow the user's left-handed swap.
    pub fn primary_button_down() -> bool {
        // SAFETY: both are plain queries with no pointers.
        let key = if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 { VK_RBUTTON } else { VK_LBUTTON };
        let state = unsafe { GetAsyncKeyState(key.0 as i32) };
        state < 0
    }
}

/// Elsewhere tao's own calls do, and every press reads as a click, until another OS needs the puck.
#[cfg(not(windows))]
mod native {
    use tauri::WebviewWindow;

    pub fn id(_window: &WebviewWindow) -> isize {
        0
    }

    pub fn foreground() -> isize {
        0
    }

    pub fn activate(_id: isize) {}

    pub fn set_shown(window: &WebviewWindow, shown: bool) {
        let _ = if shown { window.show() } else { window.hide() };
    }

    pub fn set_click_through(window: &WebviewWindow, through: bool) {
        let _ = window.set_ignore_cursor_events(through);
    }

    pub fn primary_button_down() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_disc_takes_the_pointer_but_the_space_next_to_it_does_not() {
        assert!(over_shape(240.0, 40.0, false, DISC));
        // Just left of the disc, and in the corner of its bounding box.
        assert!(!over_shape(210.0, 40.0, false, DISC));
        assert!(!over_shape(214.0, 14.0, false, DISC));
    }

    #[test]
    fn while_expanded_the_pill_takes_the_pointer() {
        // A 180 px pill spans x 88..268, y 12..68, with round ends.
        assert!(over_shape(140.0, 40.0, true, 180.0));
        assert!(over_shape(140.0, 13.0, true, 180.0));
        // Same spot while the label is in: only the disc counts.
        assert!(!over_shape(140.0, 40.0, false, 180.0));
        // Outside the round left end, though inside its bounding box.
        assert!(!over_shape(90.0, 14.0, true, 180.0));
        assert!(!over_shape(80.0, 40.0, true, 180.0));
    }

    #[test]
    fn a_press_that_barely_moved_the_window_is_a_click() {
        assert_eq!(released((100, 100), (100, 100), 1.0), Release::Click);
        // A hand's tremor: 3 logical px, at 150 %.
        assert_eq!(released((100, 100), (104, 102), 1.5), Release::Click);
    }

    #[test]
    fn a_press_that_moved_the_window_is_a_drag() {
        assert_eq!(released((100, 100), (100, 160), 1.0), Release::Moved);
        assert_eq!(released((100, 100), (107, 100), 1.5), Release::Moved);
    }
}
