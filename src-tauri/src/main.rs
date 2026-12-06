//! Desk Upright: the Tauri shell around `desk-upright-core`. It owns the windows, the tray icon and
//! the Device implementation; every decision lives in the core's runtime.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod flyout;
mod puck;
mod shell;
mod simulator;
mod tray;

use std::path::PathBuf;

use desk_upright_core::runtime::{Handle, Intent, Runtime};
use desk_upright_core::sim::SimDevice;
use desk_upright_core::store::Store;
use desk_upright_core::view::ViewState;
use tauri::{AppHandle, Manager, RunEvent, State};
use tauri_plugin_autostart::MacosLauncher;

use crate::flyout::Flyout;
use crate::puck::Puck;
use crate::shell::{LastView, TauriShell};
use crate::tray::Tray;

/// Sends the user's intents into the runtime.
pub struct Intents(pub Handle);

#[tauri::command]
fn intent(intent: Intent, intents: State<Intents>) {
    intents.0.send(intent);
}

#[tauri::command]
fn current_view(last: State<LastView>) -> Option<ViewState> {
    last.0.lock().unwrap().clone()
}

#[tauri::command]
fn toggle_flyout(app: AppHandle) {
    flyout::toggle(&app, None);
}

#[tauri::command]
fn hide_flyout(app: AppHandle) {
    flyout::hide(&app);
}

#[tauri::command]
fn set_flyout_height(app: AppHandle, height: f64) {
    flyout::set_height(&app, height);
}

/// `%APPDATA%\Desk Upright\` on Windows. The simulator keeps its own Remembered Device and
/// Statistics in a subfolder, so they never mix with the real Device's.
fn data_dir(app: &AppHandle, simulate: bool) -> tauri::Result<PathBuf> {
    let dir = app.path().config_dir()?.join("Desk Upright");
    Ok(if simulate { dir.join("Simulator") } else { dir })
}

fn main() {
    let simulate = std::env::args().any(|a| a == "--simulate");

    let app = tauri::Builder::default()
        // Must be first: a second launch, with or without --simulate, hands over to this one
        // and exits before anything else starts.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if args.iter().any(|a| a == "--simulate") {
                simulator::show(app);
            }
            flyout::show(app, None);
        }))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .manage(Flyout::new())
        .manage(Puck::new())
        .invoke_handler(tauri::generate_handler![
            intent, current_view, toggle_flyout, hide_flyout, set_flyout_height,
            puck::puck_press, puck::set_puck_pill_width,
            simulator::sim_control, simulator::sim_status
        ])
        .setup(move |app| {
            if !simulate {
                // The Bluetooth Device lands in its own ticket; until then only the simulator runs.
                eprintln!("Desk Upright can't talk to a real Upright GO 2 yet. Start it with --simulate.");
                std::process::exit(2);
            }
            let handle = app.handle().clone();
            let tray = Tray::build(&handle, simulate)?;
            app.manage(tray.clone());
            flyout::build(&handle)?;

            let last = LastView::default();
            app.manage(last.clone());
            let store = Store::new(data_dir(&handle, simulate)?);
            let device = SimDevice::new();
            app.manage(device.clone());
            simulator::build(&handle)?;
            let (runtime, intents) = Runtime::new(device, TauriShell::new(handle.clone(), tray, last), store);
            app.manage(Intents(intents));
            puck::build(&handle, runtime.settings().puck_position)?;
            tauri::async_runtime::spawn(runtime.run());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Desk Upright failed to start");

    app.run(|_app, event| {
        // Closing windows never ends the app; only Quit (which exits with a code) does.
        if let RunEvent::ExitRequested { code: None, api, .. } = event {
            api.prevent_exit();
        }
    });
}
