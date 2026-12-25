//! The backup file: a list of programs as JSON or, if AppImage files are included, a ZIP
//! archive with the same JSON as `backup.json`.

use std::collections::{BTreeMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::model::{Origin, Program, Source, matches};
use crate::project;
use crate::system::{Manager, System};

const FORMAT: &str = "reseed-backup";
/// Raise only for changes that older versions of Reseed would misread.
const VERSION: u32 = 1;
const LIST_FILE: &str = "backup.json";
pub(crate) const APPIMAGE_FOLDER: &str = "appimages/";
/// Far more than any real list needs, so a damaged file can't fill the memory.
const MAX_LIST: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backup {
    format: String,
    version: u32,
    pub created: DateTime<Utc>,
    pub system: MadeOn,
    pub programs: Vec<Entry>,
}

/// The system the backup was made on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeOn {
    pub name: String,
    pub manager: Option<Manager>,
    pub arch: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    #[serde(default)]
    pub app: bool,
    /// Web page of the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    #[serde(flatten)]
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "lowercase")]
pub enum Kind {
    Native {
        package: String,
        arch: String,
        repo: Option<String>,
    },
    Flatpak {
        app_id: String,
        branch: String,
        arch: String,
        remote: String,
        remote_url: Option<String>,
        installation: String,
    },
    AppImage {
        file_name: String,
        size: u64,
        sha256: String,
        update_info: Option<String>,
        /// Entered by the user.
        link: Option<String>,
        /// Path inside the ZIP archive, if the file itself was backed up.
        included: Option<String>,
    },
}

impl Entry {
    pub fn source(&self) -> Source {
        match self.kind {
            Kind::Native { .. } => Source::Native,
            Kind::Flatpak { .. } => Source::Flatpak,
            Kind::AppImage { .. } => Source::AppImage,
        }
    }

    pub fn technical_name(&self) -> &str {
        match &self.kind {
            Kind::Native { package, .. } => package,
            Kind::Flatpak { app_id, .. } => app_id,
            Kind::AppImage { file_name, .. } => file_name,
        }
    }

    /// Web page of the project. Older backups lack it, but some of them name a download page.
    pub fn homepage(&self) -> Option<String> {
        self.homepage.clone().or_else(|| match &self.kind {
            Kind::AppImage {
                update_info, link, ..
            } => {
                let update = update_info.as_deref().and_then(project::from_update_info);
                update.or_else(|| project::repository(link.as_deref()?))
            }
            _ => None,
        })
    }

    pub fn matches(&self, query: &str) -> bool {
        matches(query, [&self.name, self.technical_name(), &self.summary])
    }
}

#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum BackupError {
    #[error("Cancelled")]
    Cancelled,
    #[error("{path} could not be read: {reason}", path = .0.display(), reason = .1)]
    Read(PathBuf, String),
    #[error("{path} could not be saved: {reason}", path = .0.display(), reason = .1)]
    Write(PathBuf, String),
    #[error("This is not a Reseed backup.")]
    NotABackup,
    #[error("This backup was made by a newer version of Reseed. Please update Reseed.")]
    TooNew,
    #[error("The backup is damaged: {0}")]
    Damaged(String),
}

/// Shared with the user interface while a backup is being written.
#[derive(Debug, Default)]
pub struct Progress {
    done: AtomicU64,
    total: AtomicU64,
    cancelled: AtomicBool,
}

impl Progress {
    /// From 0 to 1.
    pub fn fraction(&self) -> f32 {
        let total = self.total.load(Ordering::Relaxed);
        if total == 0 {
            return 0.0;
        }
        (self.done.load(Ordering::Relaxed) as f64 / total as f64) as f32
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

/// Whether the text can be used as a download link.
pub fn is_link(text: &str) -> bool {
    let rest = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"));
    rest.is_some_and(|r| {
        !r.is_empty()
            && !r.starts_with('/')
            && !r.contains(|c: char| c.is_whitespace() || c.is_control())
    })
}

/// What to back up and how.
#[derive(Debug, Clone)]
pub struct Request {
    pub system: System,
    pub programs: Vec<Program>,
    /// Download links by AppImage path.
    pub links: BTreeMap<PathBuf, String>,
    /// Also store the AppImage files, which makes the backup a ZIP archive.
    pub include_files: bool,
}

/// Writes the backup. An existing file at `path` is only replaced once the new one is
/// complete.
pub fn save(path: &Path, request: &Request, progress: &Progress) -> Result<(), BackupError> {
    let total = request.programs.iter().map(|p| match p.origin {
        Origin::AppImage { size, .. } => size,
        _ => 0,
    });
    progress.total.store(total.sum(), Ordering::Relaxed);

    // Reading and writing can both fail in the middle; keep the more precise error.
    let mut failure = None;
    let written = replace_file(path, |file| {
        let result = if request.include_files {
            write_zip(path, file, request, progress)
        } else {
            write_json(path, file, request, progress)
        };
        result.map_err(|e| {
            failure = Some(e);
            io::Error::other("failed")
        })
    });
    match (written, failure) {
        (Ok(()), _) => Ok(()),
        (Err(_), Some(e)) => Err(e),
        (Err(e), None) => Err(write_error(path, &e)),
    }
}

fn write_error(path: &Path, error: &(impl ToString + ?Sized)) -> BackupError {
    BackupError::Write(path.into(), error.to_string())
}

fn write_json(
    path: &Path,
    file: &mut File,
    request: &Request,
    progress: &Progress,
) -> Result<(), BackupError> {
    let backup = collect(request, |appimage, _| {
        let sha256 = copy(appimage, &mut io::sink(), path, progress)?;
        Ok((sha256, None))
    })?;
    serde_json::to_writer_pretty(&mut *file, &backup).map_err(|e| write_error(path, &e))?;
    file.write_all(b"\n").map_err(|e| write_error(path, &e))
}

fn write_zip(
    path: &Path,
    file: &mut File,
    request: &Request,
    progress: &Progress,
) -> Result<(), BackupError> {
    // AppImages are compressed already.
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut zip = ZipWriter::new(file);
    let mut used = HashSet::new();
    let backup = collect(request, |appimage, file_name| {
        // Files from different folders can have the same name.
        let name = (1..)
            .map(|n| match n {
                1 => format!("{APPIMAGE_FOLDER}{file_name}"),
                n => format!("{APPIMAGE_FOLDER}{n}-{file_name}"),
            })
            .find(|name| used.insert(name.clone()))
            .expect("the numbers never run out");
        let options = options.large_file(true).unix_permissions(0o755);
        zip.start_file(&name, options)
            .map_err(|e| write_error(path, &e))?;
        let sha256 = copy(appimage, &mut zip, path, progress)?;
        Ok((sha256, Some(name)))
    })?;
    zip.start_file(LIST_FILE, options)
        .map_err(|e| write_error(path, &e))?;
    serde_json::to_writer_pretty(&mut zip, &backup).map_err(|e| write_error(path, &e))?;
    zip.finish().map_err(|e| write_error(path, &e))?;
    Ok(())
}

/// Builds the list. `store` handles an AppImage file and returns its checksum and, if it
/// was included, its path in the archive.
fn collect(
    request: &Request,
    mut store: impl FnMut(&Path, &str) -> Result<(String, Option<String>), BackupError>,
) -> Result<Backup, BackupError> {
    let mut programs = Vec::with_capacity(request.programs.len());
    for program in &request.programs {
        let kind = match program.origin.clone() {
            Origin::Native {
                package,
                arch,
                repo,
            } => Kind::Native {
                package,
                arch,
                repo,
            },
            Origin::Flatpak {
                app_id,
                branch,
                arch,
                remote,
                remote_url,
                installation,
            } => Kind::Flatpak {
                app_id,
                branch,
                arch,
                remote,
                remote_url,
                installation,
            },
            Origin::AppImage {
                path,
                size,
                update_info,
            } => {
                let file_name = path.file_name().unwrap_or_default().to_string_lossy();
                let (sha256, included) = store(&path, &file_name)?;
                Kind::AppImage {
                    file_name: file_name.into_owned(),
                    size,
                    sha256,
                    update_info,
                    link: request.links.get(&path).filter(|l| is_link(l)).cloned(),
                    included,
                }
            }
        };
        programs.push(Entry {
            name: program.name.clone(),
            summary: program.summary.clone(),
            version: program.version.clone(),
            app: program.is_app,
            homepage: program.homepage(&request.links),
            kind,
        });
    }
    Ok(Backup {
        format: FORMAT.into(),
        version: VERSION,
        created: Utc::now(),
        system: MadeOn {
            name: request.system.name.clone(),
            manager: request.system.manager,
            arch: std::env::consts::ARCH.into(),
        },
        programs,
    })
}

/// Copies a file and returns its SHA-256 checksum.
fn copy(
    from: &Path,
    to: &mut impl Write,
    target: &Path,
    progress: &Progress,
) -> Result<String, BackupError> {
    let read_error = |e: io::Error| BackupError::Read(from.into(), e.to_string());
    let mut file = File::open(from).map_err(read_error)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1024 * 1024];
    loop {
        if progress.is_cancelled() {
            return Err(BackupError::Cancelled);
        }
        let n = file.read(&mut buffer).map_err(read_error)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        to.write_all(&buffer[..n])
            .map_err(|e| write_error(target, &e))?;
        progress.done.fetch_add(n as u64, Ordering::Relaxed);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Writes to a temporary file next to `path` and moves it there if everything worked.
pub(crate) fn replace_file(
    path: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other("no file name"))?
        .to_string_lossy();
    let part = path.with_file_name(format!(".{name}.{}.part", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&part)?;
    let result = write(&mut file)
        .and_then(|()| file.sync_all())
        .and_then(|()| std::fs::rename(&part, path));
    if result.is_err() {
        // Best effort: the original error matters more.
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// Opens a backup of either kind. Files inside a ZIP archive are not unpacked.
pub fn load(path: &Path) -> Result<Backup, BackupError> {
    let read_error = |e: io::Error| BackupError::Read(path.into(), e.to_string());
    let mut file = File::open(path).map_err(read_error)?;
    let mut start = Vec::new();
    (&mut file)
        .take(4)
        .read_to_end(&mut start)
        .map_err(read_error)?;
    file.seek(SeekFrom::Start(0)).map_err(read_error)?;

    if start != b"PK\x03\x04" {
        return parse(&read_list(file).map_err(read_error)?, |_| false);
    }
    let damaged = |e: zip::result::ZipError| BackupError::Damaged(e.to_string());
    let mut zip = ZipArchive::new(file).map_err(damaged)?;
    let text = {
        let list = zip
            .by_name(LIST_FILE)
            .map_err(|_| BackupError::NotABackup)?;
        read_list(list).map_err(read_error)?
    };
    let files: HashSet<String> = zip
        .file_names()
        .map(|name| name.map(|n| n.into_owned()))
        .collect::<Result<_, _>>()
        .map_err(damaged)?;
    parse(&text, |name| files.contains(name))
}

fn read_list(from: impl Read) -> io::Result<Vec<u8>> {
    let mut text = Vec::new();
    from.take(MAX_LIST + 1).read_to_end(&mut text)?;
    if text.len() as u64 > MAX_LIST {
        return Err(io::Error::other("the file is too large"));
    }
    Ok(text)
}

fn parse(text: &[u8], in_archive: impl Fn(&str) -> bool) -> Result<Backup, BackupError> {
    #[derive(Deserialize)]
    struct Head {
        format: String,
        version: u32,
    }
    // Checked on its own, because a newer version may look different otherwise.
    let head: Head = serde_json::from_slice(text).map_err(|_| BackupError::NotABackup)?;
    if head.format != FORMAT {
        return Err(BackupError::NotABackup);
    }
    if head.version > VERSION {
        return Err(BackupError::TooNew);
    }
    let backup: Backup =
        serde_json::from_slice(text).map_err(|e| BackupError::Damaged(e.to_string()))?;
    for entry in &backup.programs {
        check(entry, &in_archive).map_err(|reason| {
            BackupError::Damaged(format!("{:?} has an invalid {reason}", entry.name))
        })?;
    }
    Ok(backup)
}

/// Backups can come from other people. Their values end up in commands and file names,
/// so nothing may look like an option or point outside a folder.
fn check(entry: &Entry, in_archive: impl Fn(&str) -> bool) -> Result<(), &'static str> {
    // A strict list, because package managers treat e.g. "*" and "@" specially.
    let word = |s: &str| {
        s.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "._+-~:".contains(c))
    };
    let file = |s: &str| {
        !matches!(s, "" | "." | "..") && !s.contains(|c: char| c.is_control() || c == '/')
    };
    let ensure = |ok: bool, what| if ok { Ok(()) } else { Err(what) };

    ensure(!entry.name.contains(char::is_control), "name")?;
    ensure(entry.homepage.as_deref().is_none_or(is_link), "homepage")?;
    match &entry.kind {
        Kind::Native { package, arch, .. } => {
            ensure(word(package), "package name")?;
            ensure(word(arch), "architecture")
        }
        Kind::Flatpak {
            app_id,
            branch,
            arch,
            remote,
            installation,
            ..
        } => {
            ensure(word(app_id), "app ID")?;
            ensure(word(branch), "branch")?;
            ensure(word(arch), "architecture")?;
            ensure(word(remote), "remote")?;
            ensure(word(installation), "installation")
        }
        Kind::AppImage {
            file_name,
            sha256,
            link,
            included,
            ..
        } => {
            ensure(file(file_name), "file name")?;
            ensure(
                sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit()),
                "checksum",
            )?;
            ensure(link.as_deref().is_none_or(is_link), "link")?;
            let stored = |path: &str| {
                path.strip_prefix(APPIMAGE_FOLDER).is_some_and(file) && in_archive(path)
            };
            ensure(included.as_deref().is_none_or(stored), "included file")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder that is deleted again at the end of the test.
    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("reseed-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn files(&self) -> Vec<String> {
            let mut names: Vec<_> = std::fs::read_dir(&self.0)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn program(name: &str, origin: Origin) -> Program {
        Program {
            name: name.into(),
            summary: "Something".into(),
            version: "1.0".into(),
            is_app: true,
            icon: None,
            homepage: (name == "GIMP").then(|| "https://gimp.org".into()),
            origin,
        }
    }

    fn request(dir: &Dir, include_files: bool) -> Request {
        let app = dir.0.join("a.AppImage");
        std::fs::create_dir_all(dir.0.join("other")).unwrap();
        let twin = dir.0.join("other/a.AppImage");
        std::fs::write(&app, "abc").unwrap();
        std::fs::write(&twin, "other").unwrap();
        let appimage = |path: &Path| Origin::AppImage {
            path: path.into(),
            size: std::fs::metadata(path).unwrap().len(),
            update_info: None,
        };
        Request {
            system: System {
                name: "Test Linux".into(),
                manager: Some(Manager::Dnf),
            },
            programs: vec![
                program(
                    "Firefox",
                    Origin::Native {
                        package: "firefox".into(),
                        arch: "x86_64".into(),
                        repo: Some("updates".into()),
                    },
                ),
                program(
                    "GIMP",
                    Origin::Flatpak {
                        app_id: "org.gimp.GIMP".into(),
                        branch: "stable".into(),
                        arch: "x86_64".into(),
                        remote: "flathub".into(),
                        remote_url: Some("https://dl.flathub.org/repo/".into()),
                        installation: "user".into(),
                    },
                ),
                program("A", appimage(&app)),
                program("Twin", appimage(&twin)),
            ],
            links: [(app, "https://example.org/a".into())].into(),
            include_files,
        }
    }

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn json_round_trip() {
        let dir = Dir::new("json");
        let path = dir.0.join("backup.json");
        let progress = Progress::default();
        save(&path, &request(&dir, false), &progress).unwrap();
        assert!((progress.fraction() - 1.0).abs() < f32::EPSILON);

        let backup = load(&path).unwrap();
        assert_eq!(backup.system.name, "Test Linux");
        assert_eq!(backup.programs.len(), 4);
        assert_eq!(backup.programs[1].technical_name(), "org.gimp.GIMP");
        assert_eq!(
            backup.programs[1].homepage().as_deref(),
            Some("https://gimp.org")
        );
        assert_eq!(backup.programs[2].homepage(), None);
        let Kind::AppImage {
            sha256,
            link,
            included,
            ..
        } = &backup.programs[2].kind
        else {
            panic!("not an AppImage");
        };
        assert_eq!(sha256, ABC);
        assert_eq!(link.as_deref(), Some("https://example.org/a"));
        assert_eq!(*included, None);
    }

    #[test]
    fn zip_contains_the_files() {
        let dir = Dir::new("zip");
        let path = dir.0.join("backup.zip");
        save(&path, &request(&dir, true), &Progress::default()).unwrap();

        let backup = load(&path).unwrap();
        let mut zip = ZipArchive::new(File::open(&path).unwrap()).unwrap();
        for (i, content) in [(2, "abc"), (3, "other")] {
            let Kind::AppImage {
                included: Some(name),
                ..
            } = &backup.programs[i].kind
            else {
                panic!("not included");
            };
            let mut text = String::new();
            zip.by_name(name)
                .unwrap()
                .read_to_string(&mut text)
                .unwrap();
            assert_eq!(text, content);
        }
    }

    #[test]
    fn a_failed_backup_keeps_the_old_one() {
        let dir = Dir::new("keep");
        let path = dir.0.join("backup.zip");
        let request = request(&dir, true);
        std::fs::write(&path, "old").unwrap();
        let before = dir.files();

        let cancelled = Progress::default();
        cancelled.cancel();
        assert_eq!(
            save(&path, &request, &cancelled),
            Err(BackupError::Cancelled)
        );
        std::fs::remove_file(dir.0.join("other/a.AppImage")).unwrap();
        assert!(matches!(
            save(&path, &request, &Progress::default()),
            Err(BackupError::Read(..))
        ));

        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
        assert_eq!(dir.files(), before);
    }

    fn list(version: u32, program: &str) -> Vec<u8> {
        format!(
            r#"{{"format":"reseed-backup","version":{version},"created":"2026-12-25T12:00:00Z",
            "system":{{"name":"X","manager":null,"arch":"x86_64"}},"programs":[{program}]}}"#
        )
        .into_bytes()
    }

    #[test]
    fn rejects_other_files() {
        let parse = |t: &[u8]| parse(t, |_| false).unwrap_err();
        assert_eq!(parse(b"hello"), BackupError::NotABackup);
        assert_eq!(parse(b"{\"version\":1}"), BackupError::NotABackup);
        assert_eq!(parse(&list(2, "")), BackupError::TooNew);
        assert!(matches!(parse(&list(1, "{}")), BackupError::Damaged(_)));
    }

    #[test]
    fn rejects_dangerous_values() {
        let native = |p: &str| {
            format!(
                r#"{{"name":"x","source":"native","package":"{p}","arch":"noarch","repo":null}}"#
            )
        };
        let appimage = |file: &str, included: &str| {
            format!(
                r#"{{"name":"x","source":"appimage","file_name":"{file}","size":1,"sha256":"{ABC}",
                "update_info":null,"link":null,"included":{included}}}"#
            )
        };
        let ok = |p: &str| parse(&list(1, p), |f| f == "appimages/a" || f == "../a").is_ok();
        assert!(ok(&native("gtk+3.0")));
        assert!(!ok(&native("--installroot=/x")));
        let page = |p: &str| native("a").replacen('{', &format!(r#"{{"homepage":"{p}","#), 1);
        assert!(ok(&page("https://a.org")));
        assert!(!ok(&page("file:///etc/passwd")));
        assert!(!ok(&page("--help")));
        assert!(!ok(&native("a b")));
        assert!(!ok(&native("*")));
        assert!(!ok(&native("@core")));
        assert!(!ok(&native("")));
        assert!(ok(&appimage("My App.AppImage", "\"appimages/a\"")));
        assert!(!ok(&appimage("../a", "null")));
        assert!(!ok(&appimage("a", "\"../a\"")));
        assert!(!ok(&appimage("a", "\"appimages/missing\"")));
    }

    #[test]
    fn recognises_links() {
        assert!(is_link("https://example.org/a.AppImage"));
        for bad in ["", "example.org", "https://", "file:///etc", "https://a b"] {
            assert!(!is_link(bad), "{bad}");
        }
    }
}
