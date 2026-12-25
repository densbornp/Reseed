//! What Reseed knows about an installed program.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::project;

/// Where programs come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    /// The distribution's own package manager.
    Native,
    Flatpak,
    AppImage,
}

impl Source {
    pub const ALL: [Self; 3] = [Self::Native, Self::Flatpak, Self::AppImage];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// Name for people, e.g. "Firefox".
    pub name: String,
    pub summary: String,
    /// Empty if unknown (common for AppImages).
    pub version: String,
    /// Has an entry in the application menu. Always true for Flatpaks and AppImages.
    pub is_app: bool,
    pub icon: Option<PathBuf>,
    /// Web page of the project, if possible the one with its source code.
    pub homepage: Option<String>,
    pub origin: Origin,
}

/// The details needed to find or install the program again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    Native {
        package: String,
        arch: String,
        /// `None` if it came from a local file or an unknown place.
        repo: Option<String>,
    },
    Flatpak {
        app_id: String,
        branch: String,
        arch: String,
        remote: String,
        /// `None` if the app was installed from a downloaded file.
        remote_url: Option<String>,
        /// "user", "system" or the name of a custom installation.
        installation: String,
    },
    AppImage {
        path: PathBuf,
        size: u64,
        /// The AppImage update information, which says where new versions are published.
        update_info: Option<String>,
    },
}

impl Program {
    pub fn source(&self) -> Source {
        match self.origin {
            Origin::Native { .. } => Source::Native,
            Origin::Flatpak { .. } => Source::Flatpak,
            Origin::AppImage { .. } => Source::AppImage,
        }
    }

    /// The technical name: package, app ID or path.
    pub fn technical_name(&self) -> String {
        match &self.origin {
            Origin::Native { package, .. } => package.clone(),
            Origin::Flatpak { app_id, .. } => app_id.clone(),
            Origin::AppImage { path, .. } => path.display().to_string(),
        }
    }

    /// Identifies the program on this system.
    pub fn key(&self) -> String {
        match &self.origin {
            Origin::Native { package, arch, .. } => format!("native:{package}.{arch}"),
            Origin::Flatpak {
                app_id,
                branch,
                installation,
                ..
            } => format!("flatpak:{installation}:{app_id}//{branch}"),
            Origin::AppImage { path, .. } => format!("appimage:{}", path.display()),
        }
    }

    /// Web page of the project. `links` are the download links the user entered.
    pub fn homepage(&self, links: &BTreeMap<PathBuf, String>) -> Option<String> {
        self.homepage.clone().or_else(|| match &self.origin {
            Origin::AppImage { path, .. } => project::repository(links.get(path)?),
            _ => None,
        })
    }

    /// Whether it is known where to get the program again.
    pub fn has_source(&self) -> bool {
        match &self.origin {
            Origin::Native { repo, .. } => repo.is_some(),
            Origin::Flatpak { remote_url, .. } => remote_url.is_some(),
            Origin::AppImage { update_info, .. } => update_info.is_some(),
        }
    }

    /// Whether every word of `query` occurs in the name, technical name or summary.
    pub fn matches(&self, query: &str) -> bool {
        matches(query, [&self.name, &self.technical_name(), &self.summary])
    }
}

/// Whether every word of `query` occurs in one of the texts, ignoring case.
pub fn matches(query: &str, texts: [&str; 3]) -> bool {
    let text = texts.join("\n").to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|w| text.contains(w))
}

/// Sorts by name, ignoring case, then by technical name so the order is stable.
pub fn sort(programs: &mut [Program]) {
    programs.sort_by_cached_key(|p| (p.name.to_lowercase(), p.technical_name()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_needs_every_word() {
        let p = Program {
            name: "Firefox".into(),
            summary: "Mozilla web browser".into(),
            version: String::new(),
            is_app: true,
            icon: None,
            homepage: None,
            origin: Origin::Native {
                package: "firefox".into(),
                arch: "x86_64".into(),
                repo: None,
            },
        };
        assert!(p.matches(""));
        assert!(p.matches("FIRE"));
        assert!(p.matches("browser fire"));
        assert!(!p.matches("fire mail"));
    }
}
