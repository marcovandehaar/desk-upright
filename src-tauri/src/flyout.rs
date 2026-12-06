//! The flyout (spec §7.4): a 360 px Mica panel above the tray, like Windows' own tray flyouts. It
//! hides when it loses focus (Mica only tints while focused). The page reports its content height
//! and the window follows in a single move-and-resize, anchored to the edge nearest the taskbar.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::window::{Effect, EffectsBuilder};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Rect, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use crate::tray::Tray;

pub const LABEL: &str = "flyout";
pub const WIDTH: f64 = 360.0;
/// Gap between the flyout and the taskbar or screen edge, as Windows' own flyouts keep.
pub const MARGIN: f64 = 12.0;
/// Until the page reports its content height.
const INITIAL_HEIGHT: f64 = 120.0;
/// Clicking the tray icon while the flyout is open first blurs (and hides) it; the click that
/// follows must not open it straight back.
const REOPEN_GUARD: Duration = Duration::from_millis(400);

/// Where the flyout sits, in physical pixels: its left edge and the edge it grows away from.
#[derive(Clone, Copy, Debug)]
struct Anchor {
    x: i32,
    edge: Edge,
    scale: f64,
}

#[derive(Clone, Copy, Debug)]
enum Edge {
    /// Taskbar at the bottom: the flyout's bottom stays put and it grows upward.
    Bottom(i32),
    /// Taskbar at the top: the flyout's top stays put and it grows downward.
    Top(i32),
}

pub struct Flyout {
    hidden_at: Mutex<Option<Instant>>,
    /// Content height in logical pixels, as last reported by the page.
    height: Mutex<f64>,
    anchor: Mutex<Option<Anchor>>,
}

impl Flyout {
    pub fn new() -> Self {
        Self { hidden_at: Mutex::new(None), height: Mutex::new(INITIAL_HEIGHT), anchor: Mutex::new(None) }
    }
}

pub fn build(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("flyout.html".into()))
        .title("Desk Upright")
        .inner_size(WIDTH, INITIAL_HEIGHT)
        .transparent(true)
        .decorations(false)
        .shadow(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .focused(false)
        .effects(EffectsBuilder::new().effect(Effect::Mica).build())
        .build()?;

    let app = app.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::Focused(false) => hide(&app),
        // Alt+F4 and friends hide the flyout; the app keeps running in the tray.
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            hide(&app);
        }
        _ => {}
    });
    Ok(window)
}

/// Tray left-click: open the flyout, or close it if it's open.
pub fn toggle(app: &AppHandle, tray_rect: Option<Rect>) {
    let Some(window) = app.get_webview_window(LABEL) else { return };
    if window.is_visible().unwrap_or(false) {
        hide(app);
        return;
    }
    let state = app.state::<Flyout>();
    let just_hidden = state.hidden_at.lock().unwrap().take().is_some_and(|t| t.elapsed() < REOPEN_GUARD);
    if !just_hidden {
        show(app, tray_rect);
    }
}

/// Open the flyout above the tray. Without a click position it uses where the tray icon is.
pub fn show(app: &AppHandle, tray_rect: Option<Rect>) {
    let Some(window) = app.get_webview_window(LABEL) else { return };
    let rect = tray_rect.or_else(|| app.state::<std::sync::Arc<Tray>>().rect());
    let anchor = place(app, rect);
    let state = app.state::<Flyout>();
    *state.anchor.lock().unwrap() = anchor;
    let height = *state.height.lock().unwrap();
    if let Some(anchor) = anchor {
        set_bounds(&window, anchor, height);
    }
    let _ = window.emit_to(LABEL, "flyout-shown", ());
    let _ = window.show();
    let _ = window.set_focus();
}

pub fn hide(app: &AppHandle) {
    let Some(window) = app.get_webview_window(LABEL) else { return };
    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
        *app.state::<Flyout>().hidden_at.lock().unwrap() = Some(Instant::now());
    }
}

/// The page's content changed height: follow it, keeping the taskbar-side edge where it is.
pub fn set_height(app: &AppHandle, height: f64) {
    let state = app.state::<Flyout>();
    let height = height.clamp(40.0, 900.0);
    *state.height.lock().unwrap() = height;
    let anchor = *state.anchor.lock().unwrap();
    if let (Some(window), Some(anchor)) = (app.get_webview_window(LABEL), anchor) {
        set_bounds(&window, anchor, height);
    }
}

/// Work out where the flyout goes on the monitor that holds the tray icon: centred over the icon,
/// kept inside the work area, on the taskbar's side of the screen.
fn place(app: &AppHandle, tray_rect: Option<Rect>) -> Option<Anchor> {
    let (monitor, icon_x) = match tray_rect {
        Some(r) => {
            // The tray reports physical pixels; scale only matters for logical positions.
            let p = r.position.to_physical::<f64>(1.0);
            let s = r.size.to_physical::<f64>(1.0);
            let cx = p.x + s.width / 2.0;
            (app.monitor_from_point(cx, p.y + s.height / 2.0).ok().flatten(), Some(cx))
        }
        None => (None, None),
    };
    let monitor = monitor.or_else(|| app.primary_monitor().ok().flatten())?;
    let scale = monitor.scale_factor();
    let work = monitor.work_area();
    let (wx, wy, ww, wh) = (work.position.x as f64, work.position.y as f64, work.size.width as f64, work.size.height as f64);
    let width = WIDTH * scale;
    let margin = MARGIN * scale;
    let right_most = wx + ww - width - margin;
    let x = icon_x.map_or(right_most, |cx| (cx - width / 2.0).clamp(wx + margin, right_most));
    let taskbar_on_top = work.position.y > monitor.position().y;
    let edge = if taskbar_on_top { Edge::Top((wy + margin).round() as i32) } else { Edge::Bottom((wy + wh - margin).round() as i32) };
    Some(Anchor { x: x.round() as i32, edge, scale })
}

fn set_bounds(window: &WebviewWindow, anchor: Anchor, height: f64) {
    let w = (WIDTH * anchor.scale).round() as i32;
    let h = (height * anchor.scale).round() as i32;
    let y = match anchor.edge {
        Edge::Bottom(b) => b - h,
        Edge::Top(t) => t,
    };
    // Window calls belong on the UI thread; this runs inline when already there.
    let win = window.clone();
    let _ = window.run_on_main_thread(move || move_and_resize(&win, anchor.x, y, w, h));
}

/// One call, so the window never shows a frame at the new size but the old position.
#[cfg(windows)]
fn move_and_resize(window: &WebviewWindow, x: i32, y: i32, w: i32, h: i32) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER};

    let hwnd = match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => HWND(h.hwnd.get() as *mut core::ffi::c_void),
        _ => return fallback_move_and_resize(window, x, y, w, h),
    };
    // SAFETY: the handle belongs to a live window owned by this process.
    if unsafe { SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE) }.is_err() {
        fallback_move_and_resize(window, x, y, w, h);
    }
}

#[cfg(not(windows))]
fn move_and_resize(window: &WebviewWindow, x: i32, y: i32, w: i32, h: i32) {
    fallback_move_and_resize(window, x, y, w, h);
}

fn fallback_move_and_resize(window: &WebviewWindow, x: i32, y: i32, w: i32, h: i32) {
    let _ = window.set_size(PhysicalSize::new(w as u32, h as u32));
    let _ = window.set_position(PhysicalPosition::new(x, y));
}
