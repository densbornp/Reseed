//! One interface for the package managers of all supported distributions.
//! Everything here only reads; installing is planned in [`crate::restore`].

mod apt;
mod dnf;
mod pacman;
mod rpm;
mod zypper;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::scan::ScanError;
use crate::system::Manager;

/// An installed package that somebody asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Listed {
    pub name: String,
    pub arch: String,
    pub version: String,
    /// `None` if it came from a local file or an unknown place.
    pub repo: Option<String>,
    pub summary: String,
    /// Web page of the project; empty if unknown.
    pub url: String,
}

/// A package that can be installed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Found {
    pub name: String,
    pub arch: String,
    pub summary: String,
}

/// Package that owns a file, with its architecture if the package manager tells.
pub(crate) type Owner = (String, Option<String>);

/// At most this many search results are worth reading.
const MAX_RESULTS: usize = 100;

impl Manager {
    /// Installed packages without those that only came along as dependencies.
    pub(crate) async fn list(self) -> Result<Vec<Listed>, ScanError> {
        match self {
            Self::Dnf => dnf::list().await,
            Self::Apt => apt::list().await,
            Self::Pacman => pacman::list().await,
            Self::Zypper => zypper::list().await,
        }
    }

    pub(crate) async fn owners(self, files: &[&str]) -> Result<HashMap<PathBuf, Owner>, ScanError> {
        if files.is_empty() {
            return Ok(HashMap::new());
        }
        match self {
            Self::Dnf | Self::Zypper => rpm::owners(files).await,
            Self::Apt => apt::owners(files).await,
            Self::Pacman => pacman::owners(files).await,
        }
    }

    /// "name.arch" of every installed package, dependencies included.
    pub(crate) async fn installed(self) -> Result<HashSet<String>, ScanError> {
        match self {
            Self::Dnf | Self::Zypper => rpm::installed().await,
            Self::Apt => apt::installed().await,
            Self::Pacman => pacman::installed().await,
        }
    }

    /// Which of these packages can be installed. The architecture is only needed for
    /// packages of a foreign one, like 32-bit libraries.
    pub(crate) async fn offers(
        self,
        packages: &[(String, Option<String>)],
    ) -> Result<Vec<Found>, ScanError> {
        if packages.is_empty() {
            return Ok(Vec::new());
        }
        let names: Vec<&str> = packages.iter().map(|(n, _)| n.as_str()).collect();
        let mut found = match self {
            Self::Dnf => dnf::offers(&names).await,
            Self::Apt => apt::offers(packages).await,
            Self::Pacman => pacman::offers().await,
            Self::Zypper => zypper::offers(&names).await,
        }?;
        // Package managers also match e.g. what a package provides.
        let names: HashSet<&str> = names.into_iter().collect();
        found.retain(|f| names.contains(f.name.as_str()));
        Ok(found)
    }

    /// Repositories that are set up, named as in [`Listed::repo`].
    pub(crate) async fn repos(self) -> Result<HashSet<String>, ScanError> {
        match self {
            Self::Dnf => dnf::repos().await,
            Self::Apt => apt::repos().await,
            Self::Pacman => pacman::repos().await,
            Self::Zypper => zypper::repos().await,
        }
    }

    /// Searches package names, best matches first.
    pub async fn search(self, query: &str) -> Result<Vec<Found>, ScanError> {
        let Some(words) = words(query) else {
            return Ok(Vec::new());
        };
        let found = match self {
            Self::Dnf => dnf::search(&words).await,
            Self::Apt => apt::search(&words).await,
            Self::Pacman => pacman::search(&words).await,
            Self::Zypper => zypper::search(&words).await,
        }?;
        Ok(rank(found, &words, |arch| self.is_native(arch)))
    }

    /// The architecture of this computer, as this package manager calls it.
    pub(crate) fn native_arch(self) -> &'static str {
        match self {
            Self::Apt => debian_arch(std::env::consts::ARCH),
            _ => std::env::consts::ARCH,
        }
    }

    /// Runs on this computer without extra libraries for another architecture.
    pub(crate) fn is_native(self, arch: &str) -> bool {
        arch == self.native_arch() || is_generic(arch)
    }

    /// How to ask for exactly this package on the command line.
    pub(crate) fn spec(self, name: &str, arch: &str) -> String {
        match self {
            Self::Dnf => format!("{name}.{arch}"),
            _ if self.is_native(arch) => name.to_string(),
            Self::Apt => format!("{name}:{arch}"),
            Self::Zypper => format!("{name}.{arch}"),
            Self::Pacman => name.to_string(),
        }
    }

    /// Program and options for installing without questions. Package names follow.
    pub(crate) fn install_command(self) -> (&'static str, Vec<&'static str>) {
        match self {
            // One package with a conflict must not stop all others.
            Self::Dnf if dnf::is_version_4() => (
                "/usr/bin/dnf",
                vec![
                    "install",
                    "--assumeyes",
                    "--skip-broken",
                    "--setopt=strict=0",
                ],
            ),
            Self::Dnf => (
                "/usr/bin/dnf",
                vec![
                    "install",
                    "--assumeyes",
                    "--skip-broken",
                    "--skip-unavailable",
                ],
            ),
            // Packages may ask questions on the terminal, even without standard input.
            Self::Apt => (
                "/usr/bin/env",
                vec![
                    "DEBIAN_FRONTEND=noninteractive",
                    "/usr/bin/apt-get",
                    "install",
                    "--yes",
                    "--no-remove",
                    "--option=Dpkg::Options::=--force-confold",
                ],
            ),
            Self::Pacman => ("/usr/bin/pacman", vec!["-S", "--needed", "--noconfirm"]),
            Self::Zypper => ("/usr/bin/zypper", vec!["--non-interactive", "install"]),
        }
    }
}

/// Name of a processor architecture on Debian.
pub(crate) fn debian_arch(arch: &str) -> &str {
    match arch {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    }
}

/// Packages without compiled code.
pub(crate) fn is_generic(arch: &str) -> bool {
    matches!(arch, "noarch" | "all" | "any")
}

/// Splits a search. `None` if it contains nothing that can be part of a package name.
fn words(query: &str) -> Option<Vec<String>> {
    let words: Vec<String> = query
        .to_lowercase()
        .split(|c: char| !(c.is_ascii_alphanumeric() || "._+-".contains(c)))
        // Would be read as an option.
        .map(|w| w.trim_start_matches('-').to_string())
        .filter(|w| !w.is_empty())
        .collect();
    (!words.is_empty()).then_some(words)
}

/// A regular expression that finds the words in this order.
fn regex(words: &[String]) -> String {
    let words: Vec<String> = words
        .iter()
        .map(|w| w.replace('.', r"\.").replace('+', r"\+"))
        .collect();
    words.join(".*")
}

fn wildcard(words: &[String]) -> String {
    format!("*{}*", words.join("*"))
}

fn rank(mut found: Vec<Found>, words: &[String], native: impl Fn(&str) -> bool) -> Vec<Found> {
    let mut seen = HashSet::new();
    found.retain(|f| native(&f.arch) && seen.insert(f.name.clone()));
    let query = words.join("-");
    found.sort_by_cached_key(|f| {
        let name = f.name.to_lowercase();
        (
            name != query,
            !name.starts_with(&words[0]),
            !name.contains(&words[0]),
            name.len(),
            name,
        )
    });
    found.truncate(MAX_RESULTS);
    found
}

/// "1:2.3-4.fc45" → "2.3": epoch and release mean nothing to users.
fn version(full: &str) -> &str {
    let v = full.split_once(':').map_or(full, |(_, v)| v);
    v.rsplit_once('-').map_or(v, |(v, _)| v)
}

/// The cells of a table row like "i+ | bash | 5.3".
fn cells(line: &str) -> Vec<&str> {
    line.split('|').map(str::trim).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_epoch_and_release() {
        assert_eq!(version("1:2.3.4-5.fc45"), "2.3.4");
        assert_eq!(version("3-3"), "3");
        assert_eq!(version("2.3"), "2.3");
    }

    #[test]
    fn searches_are_harmless() {
        assert_eq!(words("  "), None);
        assert_eq!(words("--root=/x"), Some(vec!["root".into(), "x".into()]));
        let words = words("Visual g++ 1.2").unwrap();
        assert_eq!(regex(&words), r"visual.*g\+\+.*1\.2");
        assert_eq!(wildcard(&words), "*visual*g++*1.2*");
    }

    #[test]
    fn best_matches_come_first() {
        let found = |name: &str, arch: &str| Found {
            name: name.into(),
            arch: arch.into(),
            summary: String::new(),
        };
        let list = vec![
            found("libgimp", "x86_64"),
            found("gimp-data", "noarch"),
            found("gimp", "i686"),
            found("gimp", "x86_64"),
            found("gimp", "x86_64"),
        ];
        let ranked = rank(list, &["gimp".into()], |a| a != "i686");
        let names: Vec<_> = ranked.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["gimp", "gimp-data", "libgimp"]);
    }

    #[test]
    fn names_packages_for_the_command_line() {
        assert_eq!(Manager::Dnf.spec("steam", "i686"), "steam.i686");
        assert_eq!(Manager::Apt.spec("vim", Manager::Apt.native_arch()), "vim");
        assert_eq!(Manager::Apt.spec("vim", "all"), "vim");
        assert_eq!(Manager::Apt.spec("libc6", "i386"), "libc6:i386");
        assert_eq!(Manager::Zypper.spec("vim", "noarch"), "vim");
    }
}
