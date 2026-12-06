//! The simulator control window (`--simulate` only): drives the simulated Device by hand so any
//! Indicator or flyout state can be shown on demand. A developer tool, not part of the product.

use desk_upright_core::sim::{SimControl, SimDevice, SimStatus};
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::flyout;

pub const LABEL: &str = "simulator";
const WIDTH: f64 = 360.0;
const HEIGHT: f64 = 800.0;

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("sim.html".into()))
        .title("Desk Upright Simulator")
        .inner_size(WIDTH, HEIGHT)
        .min_inner_size(320.0, 480.0)
        .visible(false)
        .build()?;

    // Next to the app: bottom right of the work area, just left of where the flyout opens, so
    // the two never cover each other. Kept within short screens.
    if let Some(monitor) = app.primary_monitor()? {
        let scale = monitor.scale_factor();
        let work = monitor.work_area();
        let pos = work.position.to_logical::<f64>(scale);
        let size = work.size.to_logical::<f64>(scale);
        // The title bar sits outside the inner size; measure it once the window exists.
        let chrome = match (window.outer_size(), window.inner_size()) {
            (Ok(o), Ok(i)) => (o.height as f64 - i.height as f64) / scale,
            _ => 32.0,
        };
        let height = HEIGHT.min(size.height - 2.0 * flyout::MARGIN - chrome);
        let x = pos.x + size.width - flyout::MARGIN - flyout::WIDTH - flyout::MARGIN - WIDTH;
        let y = pos.y + size.height - flyout::MARGIN - chrome - height;
        let _ = window.set_size(LogicalSize::new(WIDTH, height));
        let _ = window.set_position(LogicalPosition::new(x.max(pos.x), y.max(pos.y)));
    }
    let _ = window.show();

    // Closing only hides it; the tray menu, or another `--simulate` launch, brings it back.
    let w = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let _ = w.hide();
        }
    });
    Ok(())
}

pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[tauri::command]
pub fn sim_control(control: SimControl, sim: State<SimDevice>) {
    sim.control(control);
}

#[tauri::command]
pub fn sim_status(sim: State<SimDevice>) -> SimStatus {
    sim.status()
}
