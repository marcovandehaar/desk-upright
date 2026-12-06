//! The core's [`Shell`]: where the runtime's view state and requests meet Tauri.

use std::sync::{Arc, Mutex};

use desk_upright_core::runtime::Shell;
use desk_upright_core::view::ViewState;
use tauri::{AppHandle, Emitter};
use tauri_plugin_autostart::ManagerExt;

use crate::puck;
use crate::tray::Tray;

/// The last view state pushed, for windows that open (or reload) after it was sent.
#[derive(Clone, Default)]
pub struct LastView(pub Arc<Mutex<Option<ViewState>>>);

pub struct TauriShell {
    app: AppHandle,
    tray: Arc<Tray>,
    last: LastView,
}

impl TauriShell {
    pub fn new(app: AppHandle, tray: Arc<Tray>, last: LastView) -> Self {
        Self { app, tray, last }
    }
}

impl Shell for TauriShell {
    fn show(&self, view: &ViewState) {
        *self.last.0.lock().unwrap() = Some(view.clone());
        let _ = self.app.emit("view", view);
        self.tray.update(view);
        puck::follow(&self.app, view);
    }

    fn set_start_with_windows(&self, on: bool) -> anyhow::Result<()> {
        let launcher = self.app.autolaunch();
        if on {
            launcher.enable()?;
        } else {
            launcher.disable()?;
        }
        Ok(())
    }

    fn exit(&self) {
        self.app.exit(0);
    }
}
