//! Finds newer versions of Reseed on GitHub and installs them.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;

use crate::install::{Event, NewFile, STOPPED, Stop, client, command, download, web_error};
use crate::scan::appimage::is_appimage;
use crate::system::{self, Manager, System};

/// Web address of the project.
pub const PROJECT: &str = env!("CARGO_PKG_REPOSITORY");
const VERSION: &str = env!("CARGO_PKG_VERSION");
const PROGRAM: &str = "/usr/bin/reseed";
/// Updates have to be signed with the secret key that belongs to this one. It is not on
/// GitHub, so that nobody who gets access to the project there can publish updates.
const KEY: &str = include_str!("../../../packaging/reseed.pub");

/// A newer version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub version: String,
    /// `None` if it has to be installed by hand.
    pub kind: Option<Kind>,
}

/// How this copy of Reseed was installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    AppImage(PathBuf),
    Package(Manager),
}

/// The newest version, if it is newer than this one.
pub async fn newer(system: &System) -> Result<Option<Update>, String> {
    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
    }
    let repository = PROJECT.trim_start_matches("https://github.com/");
    let url = format!("https://api.github.com/repos/{repository}/releases/latest");
    let response = client(&url)?.get(url).send().await;
    let release = response
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| web_error(&e))?;
    let release: Release = release.json().await.map_err(|e| web_error(&e))?;
    Ok(
        newer_than(VERSION, &release.tag_name).map(|version| Update {
            version,
            kind: kind(system),
        }),
    )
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
    let base = format!("{PROJECT}/releases/download/v{version}");
    install_from(&base, KEY, version, kind, stop, report).await
}

async fn install_from(
    base: &str,
    key: &str,
    version: &str,
    kind: &Kind,
    stop: &Stop,
    report: &(dyn Fn(f32) + Sync),
) -> Result<(), String> {
    // Contains the version and is part of what is signed, so an old release can't be passed
    // off as a new one.
    let name = file_name(kind, version);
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
        let expected = checksum(base, key, &name).await?;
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

/// Reads the checksum of a file from the signed list in the release.
async fn checksum(base: &str, key: &str, name: &str) -> Result<String, String> {
    let list = text(&format!("{base}/SHA256SUMS.txt")).await?;
    let list = list.ok_or("The release has no checksums.")?;
    // minisign's name for signatures with this type of key.
    let signature = text(&format!("{base}/SHA256SUMS.txt.minisig2")).await?;
    let signature = signature.ok_or("This release is not signed, so it was not installed.")?;
    if !is_signed(&list, &signature, key) {
        return Err("The signature of this release is wrong, so it was not installed.".into());
    }
    find_checksum(&list, name).ok_or_else(|| "The release has no checksum for this file.".into())
}

/// `None` if the file does not exist.
async fn text(url: &str) -> Result<Option<String>, String> {
    let response = client(url)?.get(url).send().await;
    let response = response.map_err(|e| web_error(&e))?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let response = response.error_for_status().map_err(|e| web_error(&e))?;
    response.text().await.map(Some).map_err(|e| web_error(&e))
}

fn is_signed(text: &str, signature: &str, key: &str) -> bool {
    let check = || {
        let signature = Signature::decode(signature)?;
        PublicKey::decode(key)?.verify(text.as_bytes(), &signature, false)
    };
    check().is_ok()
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
    fn finds_the_checksum() {
        let sum = "AB".repeat(32);
        let list = format!("{sum}  a.deb.zsync\n{sum}  a.deb\nshort  b.deb\n");
        assert_eq!(find_checksum(&list, "a.deb"), Some("ab".repeat(32)));
        assert_eq!(find_checksum(&list, "b.deb"), None);
        assert_eq!(find_checksum(&list, "c.deb"), None);
    }

    // Made with a key that was only used for this.
    const TEST_KEY: &str = include_str!("testdata/test.pub");
    const LIST: &str = include_str!("testdata/SHA256SUMS.txt");
    const SIGNATURE: &str = include_str!("testdata/SHA256SUMS.txt.minisig2");

    #[test]
    fn accepts_only_its_own_signature() {
        assert!(PublicKey::decode(KEY).is_ok());
        assert!(is_signed(LIST, SIGNATURE, TEST_KEY));
        // Somebody else's key.
        assert!(!is_signed(LIST, SIGNATURE, KEY));
        assert!(!is_signed(
            &LIST.replacen("ab", "cd", 1),
            SIGNATURE,
            TEST_KEY
        ));
        assert!(!is_signed(&format!("{LIST}\n"), SIGNATURE, TEST_KEY));
        assert!(!is_signed(LIST, "", TEST_KEY));
        // The comment is signed too.
        let comment = SIGNATURE.replace("trusted comment: test", "trusted comment: x");
        assert!(!is_signed(LIST, &comment, TEST_KEY));
    }

    /// Serves files until the process ends and returns the address.
    fn server(files: Vec<(&'static str, Vec<u8>)>) -> String {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let lines = BufReader::new(&stream).lines().map_while(Result::ok);
                let request: Vec<String> = lines.take_while(|l| !l.is_empty()).collect();
                let path = request[0]
                    .split(' ')
                    .nth(1)
                    .unwrap()
                    .trim_start_matches('/');
                let file = files.iter().find(|(name, _)| *name == path);
                let (status, body) = match file {
                    Some((_, body)) => ("200 OK", body.as_slice()),
                    None => ("404 Not Found", &[][..]),
                };
                let length = body.len();
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
                );
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(body).unwrap();
            }
        });
        address
    }

    #[tokio::test]
    async fn installs_only_signed_releases() {
        let dir = std::env::temp_dir().join(format!("reseed-signed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Reseed.AppImage");
        let mut new = b"\x7fELF\x02\x01\x01\0AI\x02".to_vec();
        new.resize(64, 0);
        new.extend(b"new version");
        let mut forged = new.clone();
        forged.extend(b" with malware");
        let forged_list = {
            use sha2::{Digest, Sha256};
            let sum: String = Sha256::digest(&forged)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            format!("{sum}  Reseed-9.0.0-x86_64.AppImage\n")
        };
        let app = "Reseed-9.0.0-x86_64.AppImage";
        let (sums, sig) = ("SHA256SUMS.txt", "SHA256SUMS.txt.minisig2");
        let (list, signature) = (LIST.as_bytes().to_vec(), SIGNATURE.as_bytes().to_vec());

        let not_signed = vec![(app, new.clone()), (sums, list.clone())];
        let other_list = vec![
            (app, forged.clone()),
            (sums, forged_list.into_bytes()),
            (sig, signature.clone()),
        ];
        let other_file = vec![
            (app, forged),
            (sums, list.clone()),
            (sig, signature.clone()),
        ];
        let good = vec![(app, new.clone()), (sums, list), (sig, signature)];
        let old_as_new = good.clone();
        let cases = [
            (not_signed, TEST_KEY, "9.0.0", Err("not signed")),
            (
                other_list,
                TEST_KEY,
                "9.0.0",
                Err("signature of this release is wrong"),
            ),
            (
                good.clone(),
                KEY,
                "9.0.0",
                Err("signature of this release is wrong"),
            ),
            (other_file, TEST_KEY, "9.0.0", Err("damaged")),
            (
                old_as_new,
                TEST_KEY,
                "9.0.1",
                Err("no checksum for this file"),
            ),
            (good, TEST_KEY, "9.0.0", Ok(())),
        ];
        for (files, key, version, expected) in cases {
            std::fs::write(&path, "old version").unwrap();
            let kind = Kind::AppImage(path.clone());
            let base = server(files);
            let result = install_from(&base, key, version, &kind, &Stop::default(), &|_| {}).await;
            let content = std::fs::read(&path).unwrap();
            match expected {
                Ok(()) => {
                    assert_eq!(result, Ok(()));
                    assert_eq!(content, new);
                }
                Err(text) => {
                    let error = result.unwrap_err();
                    assert!(error.contains(text), "{error}");
                    assert_eq!(content, b"old version");
                }
            }
            // Nothing is left over.
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        }
        std::fs::remove_dir_all(&dir).unwrap();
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
