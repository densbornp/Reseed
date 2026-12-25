//! Fedora and RHEL packages. Lists what the user (or the installer) asked for,
//! without the dependencies that were pulled in automatically.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::{ScanError, blocking, output};
use crate::desktop::{DesktopEntry, read_dir};
use crate::icon::IconFinder;
use crate::model::{Origin, Program};

const MENU: &str = "/usr/share/applications";

pub async fn scan() -> Result<Vec<Program>, ScanError> {
    let (packages, entries) = tokio::join!(
        output(
            "dnf",
            &[
                "-q",
                "repoquery",
                "--userinstalled",
                "--qf",
                "%{name}\\t%{evr}\\t%{arch}\\t%{from_repo}\\t%{summary}\\n",
            ],
            false,
        ),
        blocking(|| read_dir(Path::new(MENU))),
    );
    let (packages, entries) = (packages?, entries?);
    let owners = owners(&entries).await?;
    blocking(move || build(&packages, &entries, &owners, &IconFinder::system())).await
}

/// "name.arch" of every installed package, dependencies included.
pub async fn installed() -> Result<HashSet<String>, ScanError> {
    let list = output("rpm", &["-qa", "--qf", "%{NAME}.%{ARCH}\\n"], false).await?;
    Ok(list.lines().map(str::to_string).collect())
}

/// `.desktop` file → "name.arch" of the package it belongs to.
type Owners = HashMap<PathBuf, String>;

async fn owners(entries: &[DesktopEntry]) -> Result<Owners, ScanError> {
    let files: Vec<&str> = entries.iter().filter_map(|e| e.path.to_str()).collect();
    if files.is_empty() {
        return Ok(Owners::new());
    }
    // Prints every file of each package, so the lines for our files are exact even if
    // two packages own the same one.
    let mut args = vec!["-qf", "--qf", "[%{=NAME}.%{=ARCH}\\t%{FILENAMES}\\n]"];
    args.extend(files);
    // rpm reports an error if any file belongs to no package, which is normal here.
    Ok(parse_owners(&output("rpm", &args, true).await?))
}

fn parse_owners(text: &str) -> Owners {
    text.lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(_, file)| file.starts_with(MENU) && file.ends_with(".desktop"))
        .map(|(package, file)| (file.into(), package.into()))
        .collect()
}

fn build(
    packages: &str,
    entries: &[DesktopEntry],
    owners: &Owners,
    icons: &IconFinder,
) -> Vec<Program> {
    let mut menu: HashMap<&str, Vec<&DesktopEntry>> = HashMap::new();
    for entry in entries.iter().filter(|e| e.visible) {
        if let Some(package) = owners.get(&entry.path) {
            menu.entry(package).or_default().push(entry);
        }
    }

    // Keyed by name and architecture: several kernels count as one program.
    let mut programs = BTreeMap::new();
    for line in packages.lines() {
        let mut fields = line.splitn(5, '\t');
        let mut next = || fields.next().map(str::trim).unwrap_or_default();
        let (package, evr, arch, repo, summary) = (next(), next(), next(), next(), next());
        if package.is_empty() || arch.is_empty() {
            continue;
        }
        let key = format!("{package}.{arch}");
        let entry = menu.get(key.as_str()).and_then(|e| main_entry(package, e));
        let program = Program {
            name: entry.map_or(package, |e| &e.name).to_string(),
            summary: summary.to_string(),
            version: version(evr).to_string(),
            is_app: entry.is_some(),
            icon: entry.and_then(|e| icons.find(&e.icon)),
            origin: Origin::Native {
                package: package.to_string(),
                arch: arch.to_string(),
                repo: known_repo(repo),
            },
        };
        programs.insert(key, program);
    }
    programs.into_values().collect()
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

/// "1:2.3-4.fc45" → "2.3": epoch and release mean nothing to users.
fn version(evr: &str) -> &str {
    let v = evr.split_once(':').map_or(evr, |(_, v)| v);
    v.rsplit_once('-').map_or(v, |(v, _)| v)
}

fn known_repo(repo: &str) -> Option<String> {
    let known = !repo.is_empty() && !repo.starts_with(['@', '<']);
    known.then(|| repo.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(file: &str, name: &str) -> DesktopEntry {
        DesktopEntry {
            path: format!("{MENU}/{file}.desktop").into(),
            name: name.into(),
            visible: true,
            ..Default::default()
        }
    }

    #[test]
    fn builds_programs_from_dnf_and_rpm_output() {
        let packages = "firefox\t0:140.0-1.fc45\tx86_64\tupdates\tMozilla Firefox\n\
                        \n\
                        kernel\t7.3.9-300.fc45\tx86_64\tupdates\tThe Linux kernel\n\
                        kernel\t7.3.10-300.fc45\tx86_64\tupdates\tThe Linux kernel\n\
                        heroic\t2.1-1\tx86_64\t@commandline\tGames\n\
                        bisq\t1.9-1\tx86_64\t<unknown>\t\n";
        let entries = [
            entry("firefox-private", "Private"),
            entry("org.mozilla.firefox", "Firefox"),
        ];
        let owners = parse_owners(
            "firefox.x86_64\t/usr/bin/firefox\n\
             firefox.x86_64\t/usr/share/applications/firefox-private.desktop\n\
             firefox.x86_64\t/usr/share/applications/org.mozilla.firefox.desktop\n",
        );
        let list = build(packages, &entries, &owners, &IconFinder::new(vec![]));
        let by_name = |n: &str| list.iter().find(|p| p.name == n).unwrap();

        assert_eq!(list.len(), 4);
        assert!(by_name("Firefox").is_app);
        assert_eq!(by_name("Firefox").version, "140.0");
        assert!(!by_name("kernel").is_app);
        assert_eq!(by_name("kernel").version, "7.3.10");
        for local in ["heroic", "bisq"] {
            assert!(matches!(
                by_name(local).origin,
                Origin::Native { repo: None, .. }
            ));
        }
    }

    #[test]
    fn strips_epoch_and_release() {
        assert_eq!(version("1:2.3.4-5.fc45"), "2.3.4");
        assert_eq!(version("2.3"), "2.3");
    }
}
