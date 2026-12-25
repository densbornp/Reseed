//! What Reseed remembers between runs, in `~/.config/reseed/config.json`.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{backup, system};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Download links the user entered for AppImages that contain none.
    pub appimage_links: BTreeMap<PathBuf, String>,
}

impl Config {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_loads() {
        let dir = std::env::temp_dir().join(format!("reseed-config-{}", std::process::id()));
        let path = dir.join("new/config.json");
        let config = Config {
            appimage_links: [("/a.AppImage".into(), "https://example.org".into())].into(),
        };
        config.save_to(&path).unwrap();
        config.save_to(&path).unwrap();
        assert_eq!(Config::load_from(&path), Some(config));
        std::fs::write(&path, "{ damaged").unwrap();
        assert_eq!(Config::load_from(&path), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
