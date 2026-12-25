//! What Reseed remembers between runs, in `~/.config/reseed/config.json`.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{backup, system};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub theme: ThemeChoice,
    /// Folders to look for AppImages in, besides the usual ones.
    pub appimage_folders: Vec<PathBuf>,
    /// Where restored AppImages go, if not to the usual folder.
    pub restore_folder: Option<PathBuf>,
    /// Restored AppImages are not added to the application menu.
    pub no_menu_entries: bool,
    /// Don't ask GitHub for new versions of Reseed.
    pub no_update_check: bool,
    /// Download links the user entered for AppImages that contain none.
    pub appimage_links: BTreeMap<PathBuf, String>,
}

impl Config {
    /// Folder that restored AppImages go to.
    pub fn restore_folder(&self) -> PathBuf {
        self.restore_folder
            .clone()
            .unwrap_or_else(default_restore_folder)
    }

    /// Folders to look for AppImages in, besides the usual ones. Contains the folder for
    /// restored ones, so they are found again.
    pub fn extra_folders(&self) -> Vec<PathBuf> {
        let mut folders = self.appimage_folders.clone();
        folders.extend(self.restore_folder.clone());
        folders
    }

    fn path() -> Option<PathBuf> {
        Some(system::config_home()?.join("reseed/config.json"))
    }

    /// The defaults if there is no usable file.
    pub fn load() -> Self {
        Self::path()
            .and_then(|p| Self::load_from(&p))
            .unwrap_or_default()
    }

    fn load_from(path: &Path) -> Option<Self> {
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    }

    pub fn save(&self) -> io::Result<()> {
        let path = Self::path().ok_or_else(|| io::Error::other("no home folder"))?;
        self.save_to(&path)
    }

    fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        backup::replace_file(path, |file| {
            serde_json::to_writer_pretty(file, self).map_err(io::Error::from)
        })
    }
}

/// `~/AppImages`, or `~/Applications` if only that exists.
fn default_restore_folder() -> PathBuf {
    let home = system::home().unwrap_or_else(|| "/".into());
    let applications = home.join("Applications");
    let appimages = home.join("AppImages");
    if !appimages.is_dir() && applications.is_dir() {
        applications
    } else {
        appimages
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_loads() {
        let dir = std::env::temp_dir().join(format!("reseed-config-{}", std::process::id()));
        let path = dir.join("new/config.json");
        let config = Config {
            theme: ThemeChoice::Dark,
            appimage_folders: vec!["/games".into()],
            restore_folder: Some("/apps".into()),
            no_menu_entries: true,
            no_update_check: true,
            appimage_links: [("/a.AppImage".into(), "https://example.org".into())].into(),
        };
        config.save_to(&path).unwrap();
        config.save_to(&path).unwrap();
        assert_eq!(Config::load_from(&path), Some(config));
        // Files of older versions lack the newer settings.
        std::fs::write(&path, r#"{"appimage_links":{}}"#).unwrap();
        assert_eq!(Config::load_from(&path), Some(Config::default()));
        std::fs::write(&path, "{ damaged").unwrap();
        assert_eq!(Config::load_from(&path), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
