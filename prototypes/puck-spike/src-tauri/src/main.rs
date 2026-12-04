//! PROTOTYPE — throwaway spike for wayfinder ticket #11: "How do we render the round puck on Windows with Tauri?"
//! Three pucks side by side on the right edge of the primary monitor:
//!   A (top)    transparent window, CSS circle + shadow, CSS hover slide-out, click-through outside the shape
//!   B (middle) opaque window clipped to a circle/pill with a Win32 region, window resized on hover
//!   C (bottom) opaque window with Windows 11 DWM rounded corners + native shadow, window resized on hover
//! plus a controls window (posture simulator) and a flyout to compare Mica / Acrylic materials.

use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tauri::window::{Effect, EffectsBuilder};
use tauri::{Emitter, LogicalPosition, LogicalSize, Manager, WebviewWindow};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{MINMAXINFO, WM_GETMINMAXINFO};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};

const COLLAPSED: f64 = 56.0;
const EXPANDED: f64 = 206.0;
static GEN_B: AtomicU64 = AtomicU64::new(0);
static GEN_C: AtomicU64 = AtomicU64::new(0);

fn hwnd(w: &WebviewWindow) -> Option<HWND> {
    match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut core::ffi::c_void)),
        _ => None,
    }
}

/// Clip the window to a pill (a circle when square), in physical pixels.
fn set_pill_region(w: &WebviewWindow, width_px: i32, height_px: i32) {
    if let Some(h) = hwnd(w) {
        unsafe {
            let rgn = CreateRoundRectRgn(0, 0, width_px + 1, height_px + 1, height_px, height_px);
            SetWindowRgn(h, Some(rgn), true);
        }
    }
}

/// Windows enforces a ~129 px minimum width on these windows; lift it so a 56 px puck is possible.
unsafe extern "system" fn minmax_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    let r = DefSubclassProc(h, msg, wp, lp);
    if msg == WM_GETMINMAXINFO {
        let mmi = lp.0 as *mut MINMAXINFO;
        (*mmi).ptMinTrackSize.x = 1;
        (*mmi).ptMinTrackSize.y = 1;
    }
    r
}

fn allow_small(w: &WebviewWindow) {
    if let Some(h) = hwnd(w) {
        unsafe { let _ = SetWindowSubclass(h, Some(minmax_proc), 1, 0); }
    }
}

#[tauri::command]
fn expand(window: WebviewWindow, expanded: bool) {
    let gen = match window.label() { "pb" => &GEN_B, "pc" => &GEN_C, _ => return };
    let my = gen.fetch_add(1, Ordering::SeqCst) + 1;
    thread::spawn(move || {
        let s = window.scale_factor().unwrap_or(1.0);
        let (Ok(pos), Ok(size)) = (window.outer_position(), window.outer_size()) else { return };
        let pos = pos.to_logical::<f64>(s);
        let size = size.to_logical::<f64>(s);
        let right = pos.x + size.width;
        let from = size.width;
        let target = if expanded { EXPANDED } else { COLLAPSED };
        let steps = 12;
        for i in 1..=steps {
            if gen.load(Ordering::SeqCst) != my { return; }
            let t = i as f64 / steps as f64;
            let e = 1.0 - (1.0 - t).powi(3);
            let w = from + (target - from) * e;
            let _ = window.set_size(LogicalSize::new(w, COLLAPSED));
            let _ = window.set_position(LogicalPosition::new(right - w, pos.y));
            if window.label() == "pb" {
                set_pill_region(&window, (w * s).round() as i32, (COLLAPSED * s).round() as i32);
            }
            thread::sleep(Duration::from_millis(14));
        }
    });
}

#[tauri::command]
fn flyout(app: tauri::AppHandle, effect: String) {
    let Some(f) = app.get_webview_window("fly") else { return };
    if effect == "hide" { let _ = f.hide(); return; }
    let eff = match effect.as_str() { "acrylic" => Some(Effect::Acrylic), "mica" => Some(Effect::Mica), "tabbed" => Some(Effect::Tabbed), _ => None };
    let _ = f.set_effects(eff.map(|x| EffectsBuilder::new().effect(x).build()));
    if let Ok(Some(m)) = f.current_monitor() {
        let s = m.scale_factor();
        let sz = m.size().to_logical::<f64>(s);
        let _ = f.set_position(LogicalPosition::new(sz.width - 372.0, sz.height - 48.0 - 12.0 - 420.0));
    }
    let _ = f.show();
    let _ = f.set_focus();
    let _ = f.emit_to("fly", "effect", effect);
}

/// Variant A: the window is bigger than the puck and transparent. Poll the cursor, let clicks through
/// outside the shape, and tell the page when to slide out.
fn hover_loop(w: WebviewWindow) {
    thread::spawn(move || {
        let _ = w.set_ignore_cursor_events(true);
        let mut hover = false;
        loop {
            thread::sleep(Duration::from_millis(30));
            let (Ok(c), Ok(p)) = (w.cursor_position(), w.outer_position()) else { continue };
            let s = w.scale_factor().unwrap_or(1.0);
            let lx = (c.x - p.x as f64) / s;
            let ly = (c.y - p.y as f64) / s;
            let (cx, cy, r) = (240.0 - 12.0 - 28.0, 40.0, 28.0);
            let in_circle = (lx - cx).powi(2) + (ly - cy).powi(2) <= r * r;
            let in_pill = lx >= 240.0 - 12.0 - EXPANDED && lx <= 240.0 - 12.0 && ly >= 12.0 && ly <= 68.0;
            let h = if hover { in_pill } else { in_circle };
            if h != hover {
                hover = h;
                let _ = w.set_ignore_cursor_events(!h);
                let _ = w.emit_to("pa", "hover", h);
            }
        }
    });
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![expand, flyout])
        .setup(|app| {
            let main = app.get_webview_window("main").unwrap();
            let mon = main.primary_monitor()?.or(main.current_monitor()?).expect("no monitor");
            let s = mon.scale_factor();
            let sz = mon.size().to_logical::<f64>(s);
            let place = |label: &str, w: f64, right_margin: f64, y: f64| {
                if let Some(win) = app.get_webview_window(label) {
                    let _ = win.set_position(LogicalPosition::new(sz.width - w - right_margin, y));
                    let _ = win.show();
                }
            };
            for l in ["pb", "pc"] {
                if let Some(w) = app.get_webview_window(l) { allow_small(&w); let _ = w.set_size(LogicalSize::new(COLLAPSED, COLLAPSED)); }
            }
            place("pa", 240.0, 12.0, 90.0);
            place("pb", COLLAPSED, 24.0, 200.0);
            place("pc", COLLAPSED, 24.0, 290.0);
            if let Some(pb) = app.get_webview_window("pb") {
                let px = (COLLAPSED * s).round() as i32;
                set_pill_region(&pb, px, px);
            }
            if let Some(pa) = app.get_webview_window("pa") { hover_loop(pa); }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running puck spike");
}
