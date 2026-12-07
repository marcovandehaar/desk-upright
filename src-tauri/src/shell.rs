//! The core's [`Shell`]: where the runtime's view state and requests meet Tauri.

use std::sync::{Arc, Mutex};

use auto_launch::{AutoLaunch, AutoLaunchBuilder, WindowsEnableMode};
use desk_upright_core::runtime::Shell;
use desk_upright_core::view::ViewState;
use tauri::{AppHandle, Emitter};

use crate::puck;
use crate::tray::Tray;

/// The last view state pushed, for windows that open (or reload) after it was sent.
#[derive(Clone, Default)]
pub struct LastView(pub Arc<Mutex<Option<ViewState>>>);

pub struct TauriShell {
    app: AppHandle,
    tray: Arc<Tray>,
    last: LastView,
    login: AutoLaunch,
}

impl TauriShell {
    pub fn new(app: AppHandle, tray: Arc<Tray>, last: LastView, login: AutoLaunch) -> Self {
        Self { app, tray, last, login }
    }
}

/// Start with Windows (spec §10): the per-user login entry (the registry `Run` key) that starts
/// this executable when the user signs in. The simulator has its own entry, which starts it in the
/// simulator, just as it keeps its own settings.
pub fn login_entry(simulate: bool) -> anyhow::Result<AutoLaunch> {
    let exe = std::env::current_exe()?;
    let mut entry = AutoLaunchBuilder::new();
    entry
        .set_app_path(&exe.display().to_string())
        // Per user, never machine-wide, even when run as administrator.
        .set_windows_enable_mode(WindowsEnableMode::CurrentUser);
    if simulate {
        entry.set_app_name("Desk Upright (Simulator)").set_args(&["--simulate"]);
    } else {
        entry.set_app_name("Desk Upright");
    }
    Ok(entry.build()?)
}

impl Shell for TauriShell {
    fn show(&self, view: &ViewState) {
        *self.last.0.lock().unwrap() = Some(view.clone());
        let _ = self.app.emit("view", view);
        self.tray.update(view);
        puck::follow(&self.app, view);
    }

    fn set_start_with_windows(&self, on: bool) -> anyhow::Result<()> {
        if on {
            self.login.enable()?;
        } else {
            self.login.disable()?;
        }
        Ok(())
    }

    fn exit(&self) {
        self.app.exit(0);
    }
}
