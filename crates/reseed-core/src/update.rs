//! Finds newer versions of Reseed on GitHub and installs them.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;

use crate::install::{Event, NewFile, STOPPED, Stop, client, command, download, web_error};
use crate::scan::appimage::is_appimage;
use crate::system::{self, Manager, System};

/// Web address of the project.
pub const PROJECT: &str = env!("CARGO_PKG_REPOSITORY");
const VERSION: &str = env!("CARGO_PKG_VERSION");
const PROGRAM: &str = "/usr/bin/reseed";

/// A newer version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub version: String,
    /// `None` if it has to be installed by hand.
    pub kind: Option<Kind>,
    /// Changes of all versions since this one, newest first.
    pub notes: Vec<Notes>,
}

/// What is new in a version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notes {
    pub version: String,
    /// Markdown.
    pub text: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    body: Option<String>,
}

/// How this copy of Reseed was installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    AppImage(PathBuf),
    Package(Manager),
}

/// The newest version, if it is newer than this one.
pub async fn newer(system: &System) -> Result<Option<Update>, String> {
    let repository = PROJECT.trim_start_matches("https://github.com/");
    let url = format!("https://api.github.com/repos/{repository}/releases?per_page=30");
    let response = client(&url)?.get(url).send().await;
    let releases = response
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| web_error(&e))?;
    let releases: Vec<Release> = releases.json().await.map_err(|e| web_error(&e))?;
    let notes = notes(VERSION, releases);
    Ok(notes.first().map(|newest| Update {
        version: newest.version.clone(),
        kind: kind(system),
        notes: notes.clone(),
    }))
}

/// Published versions that are newer than `current`, newest first.
fn notes(current: &str, releases: Vec<Release>) -> Vec<Notes> {
    /// Far more than any real text, so a mistake can't slow down the window.
    const MAX: usize = 20_000;
    let published = releases.into_iter().filter(|r| !r.draft && !r.prerelease);
    let mut notes: Vec<Notes> = published
        .filter_map(|release| {
            let text = release.body.unwrap_or_default();
            Some(Notes {
                version: newer_than(current, &release.tag_name)?,
                text: text.trim().chars().take(MAX).collect(),
            })
        })
        .collect();
    notes.sort_by_key(|n| std::cmp::Reverse(parse(&n.version)));
    notes
}

/// Web page of a version.
pub fn page(version: &str) -> String {
    format!("{PROJECT}/releases/tag/v{version}")
}

fn newer_than(current: &str, tag: &str) -> Option<String> {
    let new = parse(tag.strip_prefix('v')?)?;
    (new > parse(current)?).then(|| format!("{}.{}.{}", new[0], new[1], new[2]))
}

fn parse(version: &str) -> Option<[u32; 3]> {
    let parts: Option<Vec<u32>> = version.split('.').map(|p| p.parse().ok()).collect();
    parts?.try_into().ok()
}

fn kind(system: &System) -> Option<Kind> {
    // Releases only contain packages for this architecture.
    if std::env::consts::ARCH != "x86_64" {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    if let Some(path) = own_appimage(&exe, var("APPIMAGE"), var("APPDIR")) {
        return Some(Kind::AppImage(path));
    }
    let manager = system.manager.filter(|_| exe == Path::new(PROGRAM))?;
    let installed = match manager {
        Manager::Apt => Path::new("/var/lib/dpkg/info/reseed.list").exists(),
        Manager::Dnf | Manager::Zypper => Command::new("rpm")
            .args(["-q", "reseed"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success()),
        // There is no package for it.
        Manager::Pacman => false,
    };
    installed.then_some(Kind::Package(manager))
}

/// The AppImage this program runs from. The variables are also set for everything that is
/// started from another AppImage, like a terminal, and that one must not be replaced.
fn own_appimage(exe: &Path, file: Option<PathBuf>, folder: Option<PathBuf>) -> Option<PathBuf> {
    let folder = folder?.canonicalize().ok()?;
    if exe != folder.join("usr/bin/reseed") {
        return None;
    }
    let file = file?.canonicalize().ok().filter(|f| f.is_file())?;
    let mut header = [0; 64];
    File::open(&file).ok()?.read_exact(&mut header).ok()?;
    is_appimage(&header).then_some(file)
}

/// Name of the file in the release.
fn file_name(kind: &Kind, version: &str) -> String {
    match kind {
        Kind::AppImage(_) => format!("Reseed-{version}-x86_64.AppImage"),
        Kind::Package(Manager::Apt) => format!("reseed_{version}-1_amd64.deb"),
        Kind::Package(_) => format!("reseed-{version}-1.x86_64.rpm"),
    }
}

/// Downloads and installs a version. Reports the progress of the download; once that is at
/// 1, it can't be stopped any more.
pub async fn install(
    version: &str,
    kind: &Kind,
    stop: &Stop,
    report: &(dyn Fn(f32) + Sync),
) -> Result<(), String> {
    let name = file_name(kind, version);
    let base = format!("{PROJECT}/releases/download/v{version}");
    let folder = match kind {
        Kind::AppImage(path) => path.parent().map(Path::to_path_buf),
        Kind::Package(_) => system::cache_home().map(|c| c.join("reseed")),
    };
    // Never gets this name, because it is moved or deleted before.
    let place = folder
        .ok_or("no folder for the download")?
        .join(format!("reseed-update-{name}"));
    let mut file = NewFile::create(&place).map_err(|e| format!("{}: {e}", place.display()))?;
    let is_appimage = matches!(kind, Kind::AppImage(_));
    let progress = |event| {
        if let Event::Progress(fraction) = event {
            // The end is reported below, after the check.
            report(fraction.min(0.99));
        }
    };
    let get = async {
        let expected = checksum(&format!("{base}/SHA256SUMS.txt"), &name).await?;
        download(&format!("{base}/{name}"), &mut file, is_appimage, &progress).await?;
        Ok::<String, String>(expected)
    };
    let expected = tokio::select! {
        result = get => result?,
        () = stop.requested() => return Err(STOPPED.into()),
    };
    if file.checksum() != expected {
        return Err("The download is damaged. Please try again.".into());
    }
    report(1.0);
    match kind {
        Kind::AppImage(path) => file.replace(path),
        Kind::Package(manager) => {
            let install = package_command(*manager).ok_or("not supported")?;
            let script = AS_ROOT.replace("INSTALL", install);
            let from = file.part.to_string_lossy();
            let args = ["/bin/sh", "-c", &script, "reseed", &from, &expected, &name];
            command("pkexec", &args.map(String::from), true, stop, &|_| {}).await
        }
    }
}

/// Runs with root rights. Other programs of the user could exchange the download after it
/// was checked, so it is checked again where only root can write.
const AS_ROOT: &str = r#"set -e
folder=$(mktemp -d)
trap 'rm -r "$folder"' EXIT
cp -- "$1" "$folder/$3"
cd "$folder"
echo "$2  $3" | sha256sum --check --status || { echo "The download was changed." >&2; exit 1; }
chmod 755 .
chmod 644 "$3"
INSTALL "./$3""#;

fn package_command(manager: Manager) -> Option<&'static str> {
    match manager {
        Manager::Apt => {
            Some("DEBIAN_FRONTEND=noninteractive /usr/bin/apt-get install --yes --no-remove")
        }
        Manager::Dnf => Some("/usr/bin/dnf install --assumeyes"),
        Manager::Zypper => Some("/usr/bin/zypper --non-interactive install --allow-unsigned-rpm"),
        Manager::Pacman => None,
    }
}

/// Reads the checksum of a file from the list in the release.
async fn checksum(url: &str, name: &str) -> Result<String, String> {
    let response = client(url)?.get(url).send().await;
    let list = response
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| web_error(&e))?;
    let list = list.text().await.map_err(|e| web_error(&e))?;
    find_checksum(&list, name).ok_or_else(|| "The release has no checksum for this file.".into())
}

/// Lines like "<checksum>  <name>".
fn find_checksum(list: &str, name: &str) -> Option<String> {
    let line = list.lines().filter_map(|l| l.split_once("  "));
    let (sum, _) = line.into_iter().find(|(_, file)| *file == name)?;
    let valid = sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit());
    valid.then(|| sum.to_lowercase())
}

/// Starts the new version. The caller should exit then.
pub fn restart(kind: &Kind) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    let program = match kind {
        Kind::AppImage(path) => path.as_path(),
        Kind::Package(_) => Path::new(PROGRAM),
    };
    let mut command = Command::new(program);
    // They belong to the old version.
    for name in ["APPIMAGE", "APPDIR", "ARGV0", "OWD"] {
        command.env_remove(name);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map(drop)
        .map_err(|e| format!("{}: {e}", program.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert_eq!(newer_than("0.9.0", "v0.10.0").as_deref(), Some("0.10.0"));
        assert_eq!(newer_than("0.2.0", "v0.2.0"), None);
        assert_eq!(newer_than("0.2.0", "v0.1.9"), None);
        assert_eq!(newer_than("0.2.0", "v0.3.0-rc.1"), None);
        assert_eq!(newer_than("0.2.0", "nightly"), None);
        // Becomes part of web addresses and file names.
        assert_eq!(newer_than("0.2.0", "v1.0.0/../x"), None);
        assert_eq!(newer_than("0.2.0", "v+1.0.0").as_deref(), Some("1.0.0"));
        assert!(parse(VERSION).is_some());
        assert_eq!(
            page("0.3.0"),
            "https://github.com/densbornp/Reseed/releases/tag/v0.3.0"
        );
    }

    #[test]
    fn collects_the_changes_since_this_version() {
        let releases = r#"[
            {"tag_name":"v2.0.0","draft":true,"body":"not published"},
            {"tag_name":"v1.10.0","body":" - new\r\n","html_url":"x"},
            {"tag_name":"v1.11.0","prerelease":true,"body":"a test"},
            {"tag_name":"v1.9.0","body":null},
            {"tag_name":"v1.2.0","body":"this one"},
            {"tag_name":"v1.1.0","body":"older"}]"#;
        let releases: Vec<Release> = serde_json::from_str(releases).unwrap();
        let note = |version: &str, text: &str| Notes {
            version: version.into(),
            text: text.into(),
        };
        assert_eq!(
            notes("1.2.0", releases),
            [note("1.10.0", "- new"), note("1.9.0", "")]
        );
    }

    #[test]
    fn finds_the_checksum() {
        let sum = "AB".repeat(32);
        let list = format!("{sum}  a.deb.zsync\n{sum}  a.deb\nshort  b.deb\n");
        assert_eq!(find_checksum(&list, "a.deb"), Some("ab".repeat(32)));
        assert_eq!(find_checksum(&list, "b.deb"), None);
        assert_eq!(find_checksum(&list, "c.deb"), None);
    }

    #[test]
    fn replaces_only_its_own_appimage() {
        let dir = std::env::temp_dir().join(format!("reseed-own-{}", std::process::id()));
        let mount = dir.join("mount");
        std::fs::create_dir_all(&mount).unwrap();
        let dir = dir.canonicalize().unwrap();
        let mount = dir.join("mount");
        let file = dir.join("a.AppImage");
        let mut content = b"\x7fELF\x02\x01\x01\0AI\x02".to_vec();
        content.resize(64, 0);
        std::fs::write(&file, &content).unwrap();
        let own = |exe: &Path| own_appimage(exe, Some(file.clone()), Some(mount.clone()));
        assert_eq!(own(&mount.join("usr/bin/reseed")), Some(file.clone()));
        // Started from the terminal in another AppImage.
        assert_eq!(own(Path::new("/usr/bin/reseed")), None);
        std::fs::write(&file, "something else").unwrap();
        assert_eq!(own(&mount.join("usr/bin/reseed")), None);
        assert_eq!(own_appimage(Path::new("/usr/bin/reseed"), None, None), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Runs the script for root as the current user, with `cat` instead of an installation.
    #[test]
    fn checks_again_as_root() {
        let file = std::env::temp_dir().join(format!("reseed-root-{}", std::process::id()));
        std::fs::write(&file, "abc").unwrap();
        let script = AS_ROOT.replace("INSTALL", "cat");
        let run = |sum: &str| {
            Command::new("/bin/sh")
                .args([
                    "-c",
                    &script,
                    "reseed",
                    &file.to_string_lossy(),
                    sum,
                    "a.deb",
                ])
                .output()
                .unwrap()
        };
        let good = run("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(good.status.success());
        assert_eq!(good.stdout, b"abc");
        let bad = run(&"0".repeat(64));
        assert!(!bad.status.success() && bad.stdout.is_empty());
        std::fs::remove_file(&file).unwrap();
    }
}
