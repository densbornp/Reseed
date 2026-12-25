//! Packages of the distribution, joined with their entries in the application menu.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::{ScanError, blocking};
use crate::desktop::{DesktopEntry, read_dir};
use crate::icon::IconFinder;
use crate::manager::{Listed, Owner};
use crate::model::{Origin, Program};
use crate::system::Manager;

const MENU: &str = "/usr/share/applications";

pub async fn scan(manager: Manager) -> Result<Vec<Program>, ScanError> {
    let (packages, entries) =
        tokio::try_join!(manager.list(), blocking(|| read_dir(Path::new(MENU))))?;
    let files: Vec<&str> = entries.iter().filter_map(|e| e.path.to_str()).collect();
    let owners = manager.owners(&files).await?;
    blocking(move || build(packages, &entries, &owners, &IconFinder::system())).await
}

fn build(
    packages: Vec<Listed>,
    entries: &[DesktopEntry],
    owners: &HashMap<PathBuf, Owner>,
    icons: &IconFinder,
) -> Vec<Program> {
    let mut menu: HashMap<&Owner, Vec<&DesktopEntry>> = HashMap::new();
    for entry in entries.iter().filter(|e| e.visible) {
        if let Some(owner) = owners.get(&entry.path) {
            menu.entry(owner).or_default().push(entry);
        }
    }
    packages
        .into_iter()
        .map(|p| {
            let exact = menu.get(&(p.name.clone(), Some(p.arch.clone())));
            let entries = exact.or_else(|| menu.get(&(p.name.clone(), None)));
            let entry = entries.and_then(|e| main_entry(&p.name, e));
            Program {
                name: entry.map_or_else(|| p.name.clone(), |e| e.name.clone()),
                summary: p.summary,
                version: p.version,
                is_app: entry.is_some(),
                icon: entry.and_then(|e| icons.find(&e.icon)),
                origin: Origin::Native {
                    package: p.name,
                    arch: p.arch,
                    repo: p.repo,
                },
            }
        })
        .collect()
}

/// The menu entry that stands for the whole package: the one named like the package,
/// otherwise the one with the shortest file name.
fn main_entry<'a>(package: &str, entries: &[&'a DesktopEntry]) -> Option<&'a DesktopEntry> {
    let package = package.to_lowercase();
    entries.iter().copied().min_by_key(|e| {
        let stem = e.path.file_stem().unwrap_or_default().to_string_lossy();
        let stem = stem.to_lowercase();
        let last = stem.rsplit('.').next().unwrap_or_default();
        (last != package && stem != package, stem.len())
    })
}

/// "name.arch" of every installed system package, including automatic dependencies.
pub async fn installed(manager: Manager) -> Result<HashSet<String>, ScanError> {
    manager.installed().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_the_main_menu_entry() {
        let entry = |file: &str, name: &str| DesktopEntry {
            path: format!("{MENU}/{file}.desktop").into(),
            name: name.into(),
            visible: true,
            ..Default::default()
        };
        let package = |name: &str, arch: &str| Listed {
            name: name.into(),
            arch: arch.into(),
            version: "1".into(),
            repo: None,
            summary: String::new(),
        };
        let entries = [
            entry("firefox-private", "Private"),
            entry("org.mozilla.firefox", "Firefox"),
            entry("htop", "Htop"),
        ];
        let owner = |i: usize, name: &str, arch: Option<&str>| {
            let owner = (name.to_string(), arch.map(String::from));
            (entries[i].path.clone(), owner)
        };
        let owners = [
            owner(0, "firefox", Some("x86_64")),
            owner(1, "firefox", Some("x86_64")),
            owner(2, "htop", None),
        ]
        .into();
        let list = build(
            vec![
                package("firefox", "x86_64"),
                package("firefox", "i686"),
                package("htop", "any"),
                package("bash", "x86_64"),
            ],
            &entries,
            &owners,
            &IconFinder::new(vec![]),
        );
        let short: Vec<_> = list.iter().map(|p| (p.name.as_str(), p.is_app)).collect();
        assert_eq!(
            short,
            [
                ("Firefox", true),
                ("firefox", false),
                ("Htop", true),
                ("bash", false)
            ]
        );
    }
}
