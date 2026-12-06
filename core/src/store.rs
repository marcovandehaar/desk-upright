//! Settings and Statistics on disk (spec §10): `settings.json` and `statistics.json` in the app's
//! config folder. Writes go to a temporary file first so a crash never leaves half a file.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::device::DeviceId;
use crate::statistics::{DayRecord, Statistics};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub start_with_windows: bool,
    pub connect_automatically: bool,
    /// The floating indicator (puck) is shown.
    pub indicator_shown: bool,
    /// The puck window's top-left corner in physical (desktop) pixels, once the user has moved
    /// it. Physical, because logical positions are ambiguous across monitors with different scales.
    pub puck_position: Option<(f64, f64)>,
    pub remembered_device: Option<DeviceId>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            start_with_windows: false,
            connect_automatically: true,
            indicator_shown: true,
            puck_position: None,
            remembered_device: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn load_settings(&self) -> Settings {
        read_json(&self.dir.join("settings.json")).unwrap_or_default()
    }

    pub fn save_settings(&self, s: &Settings) -> io::Result<()> {
        write_json(&self.dir, "settings.json", s)
    }

    pub fn load_statistics(&self) -> Statistics {
        Statistics::from_records(read_json::<Vec<DayRecord>>(&self.dir.join("statistics.json")).unwrap_or_default())
    }

    pub fn save_statistics(&self, s: &Statistics) -> io::Result<()> {
        write_json(&self.dir, "statistics.json", &s.records())
    }
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_json<T: Serialize>(dir: &Path, name: &str, value: &T) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{name}.tmp"));
    fs::write(&tmp, serde_json::to_vec_pretty(value)?)?;
    fs::rename(tmp, dir.join(name))
}
