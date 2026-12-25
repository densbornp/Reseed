//! Compares a backup with what is installed here.

use std::collections::HashSet;

use crate::backup::{Entry, Kind, MadeOn};
use crate::model::{Origin, Program};
use crate::system::System;

/// Everything installed on this system, in a form that is quick to look up.
#[derive(Debug, Clone, Default)]
pub struct Installed {
    /// "name.arch", as the system's package manager reports it.
    packages: HashSet<String>,
    package_names: HashSet<String>,
    flatpaks: HashSet<(String, String)>,
    /// File names and program names in lower case.
    appimages: HashSet<String>,
}

impl Installed {
    pub fn new<'a>(
        packages: &HashSet<String>,
        programs: impl IntoIterator<Item = &'a Program>,
    ) -> Self {
        let mut installed = Self {
            packages: packages.clone(),
            package_names: packages
                .iter()
                .map(|p| {
                    p.rsplit_once('.')
                        .map_or(p.as_str(), |(name, _)| name)
                        .into()
                })
                .collect(),
            ..Self::default()
        };
        for program in programs {
            match &program.origin {
                Origin::Native { .. } => {}
                Origin::Flatpak { app_id, branch, .. } => {
                    installed.flatpaks.insert((app_id.clone(), branch.clone()));
                }
                Origin::AppImage { path, .. } => {
                    let file = path.file_name().unwrap_or_default().to_string_lossy();
                    installed.appimages.insert(file.to_lowercase());
                    installed.appimages.insert(program.name.to_lowercase());
                }
            }
        }
        installed
    }

    pub fn has_package(&self, name: &str) -> bool {
        self.package_names.contains(name)
    }

    /// `same_kind`: see the function of that name. Otherwise only package names are
    /// compared, as architectures are named differently.
    pub fn contains(&self, entry: &Entry, same_kind: bool) -> bool {
        match &entry.kind {
            Kind::Native { package, arch, .. } if same_kind => {
                self.packages.contains(&format!("{package}.{arch}"))
            }
            Kind::Native { package, .. } => self.package_names.contains(package),
            Kind::Flatpak { app_id, branch, .. } => {
                self.flatpaks.contains(&(app_id.clone(), branch.clone()))
            }
            Kind::AppImage { file_name, .. } => {
                self.appimages.contains(&file_name.to_lowercase())
                    || self.appimages.contains(&entry.name.to_lowercase())
            }
        }
    }
}

/// Packages have the same names and architectures on both systems.
pub fn same_kind(backup: &MadeOn, system: &System) -> bool {
    backup.manager.is_some()
        && backup.manager == system.manager
        && backup.arch == std::env::consts::ARCH
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, kind: Kind) -> Entry {
        Entry {
            name: name.into(),
            summary: String::new(),
            version: String::new(),
            app: true,
            homepage: None,
            kind,
        }
    }

    fn package(name: &str, arch: &str) -> Entry {
        let kind = Kind::Native {
            package: name.into(),
            arch: arch.into(),
            repo: None,
        };
        entry(name, kind)
    }

    #[test]
    fn compares_every_source() {
        let program = |name: &str, origin| Program {
            name: name.into(),
            summary: String::new(),
            version: String::new(),
            is_app: true,
            icon: None,
            homepage: None,
            origin,
        };
        let flatpak = program(
            "GIMP",
            Origin::Flatpak {
                app_id: "org.gimp.GIMP".into(),
                branch: "stable".into(),
                arch: "x86_64".into(),
                remote: "flathub".into(),
                remote_url: None,
                installation: "user".into(),
            },
        );
        let appimage = program(
            "Obsidian",
            Origin::AppImage {
                path: "/x/obsidian.appimage".into(),
                size: 1,
                update_info: None,
            },
        );
        let packages = ["python3.14.x86_64", "steam.i686"].map(String::from).into();
        let here = Installed::new(&packages, [&flatpak, &appimage]);

        assert!(here.contains(&package("python3.14", "x86_64"), true));
        assert!(!here.contains(&package("steam", "x86_64"), true));
        assert!(here.contains(&package("steam", "amd64"), false));
        assert!(!here.contains(&package("vim", "amd64"), false));

        let gimp = |branch: &str| {
            let kind = Kind::Flatpak {
                app_id: "org.gimp.GIMP".into(),
                branch: branch.into(),
                arch: "x86_64".into(),
                remote: "flathub".into(),
                remote_url: None,
                installation: "system".into(),
            };
            entry("GIMP", kind)
        };
        assert!(here.contains(&gimp("stable"), true));
        assert!(!here.contains(&gimp("beta"), true));

        let image = |name: &str, file: &str| {
            let kind = Kind::AppImage {
                file_name: file.into(),
                size: 1,
                sha256: String::new(),
                update_info: None,
                link: None,
                included: None,
            };
            entry(name, kind)
        };
        assert!(here.contains(&image("obsidian", "Obsidian-1.6.AppImage"), true));
        assert!(here.contains(&image("Notes", "obsidian.appimage"), true));
        assert!(!here.contains(&image("Session", "session.appimage"), true));
    }
}
