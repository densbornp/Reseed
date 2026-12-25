//! Carries out the steps planned by [`crate::restore`].

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::watch;

use crate::restore::{AppImageSource, Step, Work};
use crate::scan::appimage::is_appimage;

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Started(usize),
    /// Output of the running step.
    Line(String),
    /// From 0 to 1, for downloads.
    Progress(f32),
    Finished(usize, Result<(), String>),
}

/// Asks a running installation to stop. Clones belong together.
#[derive(Debug, Clone)]
pub struct Stop(Arc<watch::Sender<bool>>);

impl Default for Stop {
    fn default() -> Self {
        Self(Arc::new(watch::Sender::new(false)))
    }
}

impl Stop {
    pub fn request(&self) {
        self.0.send_replace(true);
    }

    pub fn is_requested(&self) -> bool {
        *self.0.borrow()
    }

    async fn requested(&self) {
        // Can't fail: `self` keeps the sender alive.
        let _ = self.0.subscribe().wait_for(|stop| *stop).await;
    }
}

const STOPPED: &str = "Stopped";

/// Runs all steps in order. A failed step doesn't stop the following ones.
pub async fn run(steps: &[Step], backup: &Path, stop: &Stop, report: &(dyn Fn(Event) + Sync)) {
    for (i, step) in steps.iter().enumerate() {
        if stop.is_requested() {
            report(Event::Finished(i, Err(STOPPED.into())));
            continue;
        }
        report(Event::Started(i));
        let result = match &step.work {
            Work::Command {
                program,
                args,
                root,
            } => command(program, args, *root, stop, report).await,
            Work::AppImage {
                from,
                sha256,
                target,
            } => appimage(from, sha256, target, backup, stop, report).await,
        };
        report(Event::Finished(i, result));
    }
}

// ---- commands -----------------------------------------------------------------

async fn command(
    program: &str,
    args: &[String],
    root: bool,
    stop: &Stop,
    report: &(dyn Fn(Event) + Sync),
) -> Result<(), String> {
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{program} could not be started: {e}"))?;
    let pid = child.id();
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let work = async {
        let (_, error) = tokio::join!(lines(stdout, report), lines(stderr, report));
        child.wait().await.map(|status| (status, error))
    };
    tokio::pin!(work);
    let status = tokio::select! {
        status = &mut work => status,
        // Interrupting a system-wide installation could leave it half done, and we lack
        // the rights to do so anyway.
        () = stop.requested(), if !root => {
            // Not SIGINT: programs started from a background shell ignore it.
            signal(pid, "-TERM").await;
            if tokio::time::timeout(GRACE, &mut work).await.is_err() {
                signal(pid, "-KILL").await;
                let _ = work.await;
            }
            return Err(STOPPED.into());
        }
    };
    let (status, error) = status.map_err(|e| e.to_string())?;
    match (program, status.code()) {
        _ if status.success() => Ok(()),
        ("pkexec", Some(126)) => Err("The password prompt was cancelled.".into()),
        ("pkexec", Some(127)) => Err("Not allowed: the password was not accepted.".into()),
        _ if error.is_some() => Err(error.unwrap_or_default()),
        (_, Some(code)) => Err(format!("Failed with exit code {code}")),
        _ => Err("The command was terminated.".into()),
    }
}

/// How long a program may take to clean up after it was asked to stop.
const GRACE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });

async fn signal(pid: Option<u32>, signal: &str) {
    if let Some(pid) = pid {
        let pid = pid.to_string();
        let _ = Command::new("kill").args([signal, &pid]).status().await;
    }
}

/// Reports output line by line and returns the last line. Progress displays end their lines with a carriage return.
async fn lines(
    from: Option<impl AsyncRead + Unpin>,
    report: &(dyn Fn(Event) + Sync),
) -> Option<String> {
    let mut from = from?;
    let mut last = None;
    let mut line = Vec::new();
    let mut buffer = [0; 4096];
    let mut send = |line: &mut Vec<u8>| {
        let text = clean(&String::from_utf8_lossy(line));
        line.clear();
        if !text.is_empty() {
            last = Some(text.clone());
            report(Event::Line(text));
        }
    };
    while let Ok(n @ 1..) = from.read(&mut buffer).await {
        for byte in &buffer[..n] {
            match byte {
                b'\n' | b'\r' => send(&mut line),
                // Longer lines are split, so they can't fill the memory.
                _ if line.len() >= 4000 => send(&mut line),
                _ => line.push(*byte),
            }
        }
    }
    send(&mut line);
    last
}

/// Removes colours and other terminal control sequences.
fn clean(line: &str) -> String {
    let mut text = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.next() == Some('[') {
                chars.find(|c| c.is_ascii_alphabetic());
            }
        } else if c == '\t' {
            text.push(' ');
        } else if !c.is_control() {
            text.push(c);
        }
    }
    text.trim_end().to_string()
}

// ---- AppImages ----------------------------------------------------------------

async fn appimage(
    from: &AppImageSource,
    sha256: &str,
    target: &Path,
    backup: &Path,
    stop: &Stop,
    report: &(dyn Fn(Event) + Sync),
) -> Result<(), String> {
    let mut file = NewFile::create(target).map_err(|e| file_error(target, &e))?;
    let (url, digest) = match from {
        AppImageSource::Backup(name) => {
            let (name, backup, stop) = (name.clone(), backup.to_path_buf(), stop.clone());
            let file = tokio::task::spawn_blocking(move || {
                unpack(&backup, &name, &mut file, &stop).map(|()| file)
            })
            .await
            .map_err(|e| e.to_string())??;
            if file.checksum() != sha256 {
                return Err("The file in the backup is damaged.".into());
            }
            return file.finish();
        }
        AppImageSource::Url(url) => (url.clone(), None),
        AppImageSource::GitHub {
            owner,
            repo,
            tag,
            pattern,
        } => tokio::select! {
            asset = github(owner, repo, tag, pattern) => {
                let asset = asset?;
                (asset.browser_download_url, asset.digest)
            }
            () = stop.requested() => return Err(STOPPED.into()),
        },
    };
    report(Event::Line(format!("Downloading {url}")));
    tokio::select! {
        result = download(&url, &mut file, report) => result?,
        () = stop.requested() => return Err(STOPPED.into()),
    }
    let checksum = file.checksum();
    let expected = digest.as_deref().and_then(|d| d.strip_prefix("sha256:"));
    if expected.is_some_and(|e| !e.eq_ignore_ascii_case(&checksum)) {
        return Err("The download is damaged. Please try again.".into());
    }
    report(Event::Line(if checksum == sha256 {
        "The file is identical to the one that was backed up.".into()
    } else {
        "Note: this is not the same file as in the backup, probably a newer version.".into()
    }));
    file.finish()
}

fn file_error(path: &Path, error: &io::Error) -> String {
    format!("{}: {error}", path.display())
}

/// A file that only appears under its name once it is complete.
struct NewFile {
    target: PathBuf,
    part: PathBuf,
    file: File,
    hash: Sha256,
    /// The first bytes, to recognise the file type.
    start: Vec<u8>,
}

impl NewFile {
    fn create(target: &Path) -> io::Result<Self> {
        let folder = target.parent().ok_or(io::ErrorKind::InvalidInput)?;
        std::fs::create_dir_all(folder)?;
        if target.symlink_metadata().is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "a file with this name already exists",
            ));
        }
        let name = target.file_name().unwrap_or_default().to_string_lossy();
        let part = folder.join(format!(".{name}.{}.part", std::process::id()));
        Ok(Self {
            target: target.into(),
            file: File::create_new(&part)?,
            part,
            hash: Sha256::new(),
            start: Vec::new(),
        })
    }

    fn write(&mut self, data: &[u8]) -> Result<(), String> {
        let missing = 64 - self.start.len();
        self.start.extend(data.iter().take(missing));
        self.hash.update(data);
        self.file
            .write_all(data)
            .map_err(|e| file_error(&self.target, &e))
    }

    fn checksum(&self) -> String {
        let hash = self.hash.clone().finalize();
        hash.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn is_appimage(&self) -> bool {
        self.start.as_slice().try_into().is_ok_and(is_appimage)
    }

    fn finish(self) -> Result<(), String> {
        if !self.is_appimage() {
            return Err("This is not an AppImage.".into());
        }
        let done = self
            .file
            .set_permissions(PermissionsExt::from_mode(0o755))
            .and_then(|()| self.file.sync_all())
            .and_then(|()| {
                if self.target.symlink_metadata().is_ok() {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                std::fs::rename(&self.part, &self.target)
            });
        done.map_err(|e| file_error(&self.target, &e))
    }
}

impl Drop for NewFile {
    fn drop(&mut self) {
        // Already gone if it was finished.
        let _ = std::fs::remove_file(&self.part);
    }
}

fn unpack(backup: &Path, name: &str, to: &mut NewFile, stop: &Stop) -> Result<(), String> {
    let archive = File::open(backup).map_err(|e| file_error(backup, &e))?;
    let mut zip = zip::ZipArchive::new(archive).map_err(|e| e.to_string())?;
    let mut entry = zip.by_name(name).map_err(|e| e.to_string())?;
    let mut buffer = vec![0; 1024 * 1024];
    loop {
        if stop.is_requested() {
            return Err(STOPPED.into());
        }
        match entry.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(n) => to.write(&buffer[..n])?,
            Err(e) => return Err(file_error(backup, &e)),
        }
    }
}

fn client(url: &str) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("reseed")
        // Never fall back from an encrypted address to an unencrypted one.
        .https_only(url.starts_with("https://"))
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| web_error(&e))
}

/// The innermost cause says what is wrong; the outer ones only repeat the address.
fn web_error(error: &reqwest::Error) -> String {
    let mut cause: &dyn std::error::Error = error;
    while let Some(source) = cause.source() {
        cause = source;
    }
    format!("Download failed: {cause}")
}

async fn download(
    url: &str,
    file: &mut NewFile,
    report: &(dyn Fn(Event) + Sync),
) -> Result<(), String> {
    let response = client(url)?.get(url).send().await;
    let mut response = response
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| web_error(&e))?;
    let total = response.content_length();
    let (mut done, mut reported) = (0u64, 0.0);
    while let Some(chunk) = response.chunk().await.map_err(|e| web_error(&e))? {
        file.write(&chunk)?;
        if file.start.len() == 64 && !file.is_appimage() {
            return Err(format!(
                "The link leads to a web page or another file, not to an AppImage. \
                 Open it in your browser: {url}"
            ));
        }
        done += chunk.len() as u64;
        if let Some(total) = total.filter(|t| *t > 0) {
            let fraction = (done as f64 / total as f64) as f32;
            if fraction - reported >= 0.01 {
                reported = fraction;
                report(Event::Progress(fraction));
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    /// "sha256:…"
    digest: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Release {
    assets: Vec<Asset>,
}

async fn github(owner: &str, repo: &str, tag: &str, pattern: &str) -> Result<Asset, String> {
    let base = format!("https://api.github.com/repos/{owner}/{repo}/releases");
    let get = async |url: String| {
        let response = client(&url)?.get(url).send().await;
        response
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| web_error(&e))
    };
    let releases: Vec<Release> = match tag {
        // Names from the AppImage specification for "newest, including previews".
        "latest-pre" | "latest-all" => get(format!("{base}?per_page=5")).await?.json().await,
        "latest" => {
            let release = get(format!("{base}/latest")).await?;
            release.json().await.map(|r| vec![r])
        }
        tag => {
            let release = get(format!("{base}/tags/{tag}")).await?;
            release.json().await.map(|r| vec![r])
        }
    }
    .map_err(|e| web_error(&e))?;
    releases
        .into_iter()
        .flat_map(|r| r.assets)
        .find(|a| glob(pattern, &a.name))
        .ok_or_else(|| format!("github.com/{owner}/{repo} no longer offers {pattern}"))
}

/// Whether `text` matches `pattern`, where `*` stands for anything.
fn glob(pattern: &str, text: &str) -> bool {
    let Some((start, rest)) = pattern.split_once('*') else {
        return pattern == text;
    };
    let Some(mut text) = text.strip_prefix(start) else {
        return false;
    };
    let mut parts: Vec<&str> = rest.split('*').collect();
    let end = parts.pop().unwrap_or_default();
    for part in parts {
        match text.find(part) {
            Some(at) => text = &text[at + part.len()..],
            None => return false,
        }
    }
    text.ends_with(end)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    fn step(program: &str, args: &[&str]) -> Step {
        Step {
            title: String::new(),
            work: Work::Command {
                program: program.into(),
                args: args.iter().map(ToString::to_string).collect(),
                root: false,
            },
        }
    }

    async fn events(steps: &[Step], stop: &Stop) -> Vec<Event> {
        let events = Mutex::new(Vec::new());
        run(steps, Path::new("/"), stop, &|e| {
            events.lock().unwrap().push(e);
        })
        .await;
        events.into_inner().unwrap()
    }

    #[tokio::test]
    async fn reports_output_and_continues_after_a_failure() {
        let steps = [
            step("sh", &["-c", "printf 'a\\r\\033[1mb\\033[0m\\n'; exit 3"]),
            step("reseed-does-not-exist", &[]),
            step("true", &[]),
            step("sh", &["-c", "echo no space >&2; exit 1"]),
        ];
        let events = events(&steps, &Stop::default()).await;
        assert_eq!(
            events[..4],
            [
                Event::Started(0),
                Event::Line("a".into()),
                Event::Line("b".into()),
                Event::Finished(0, Err("Failed with exit code 3".into())),
            ]
        );
        assert!(matches!(events[5], Event::Finished(1, Err(_))));
        assert_eq!(events[7], Event::Finished(2, Ok(())));
        assert_eq!(
            events.last(),
            Some(&Event::Finished(3, Err("no space".into())))
        );
    }

    #[tokio::test]
    async fn stops_the_running_and_all_following_steps() {
        let steps = [step("sleep", &["30"]), step("true", &[])];
        let stop = Stop::default();
        let request = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            stop.request();
        };
        let start = std::time::Instant::now();
        let (events, ()) = tokio::join!(events(&steps, &stop), request);
        assert!(start.elapsed() < Duration::from_secs(10));
        assert_eq!(
            events,
            [
                Event::Started(0),
                Event::Finished(0, Err(STOPPED.into())),
                Event::Finished(1, Err(STOPPED.into())),
            ]
        );
    }

    #[tokio::test]
    async fn stops_programs_that_ignore_signals() {
        let script = "trap '' INT TERM; while :; do read -t 1 x </dev/zero; done";
        let steps = [step("bash", &["-c", script])];
        let stop = Stop::default();
        let request = async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            stop.request();
        };
        let start = std::time::Instant::now();
        let (events, ()) = tokio::join!(events(&steps, &stop), request);
        assert!(start.elapsed() < Duration::from_secs(10));
        assert_eq!(
            events.last(),
            Some(&Event::Finished(0, Err(STOPPED.into())))
        );
    }

    #[test]
    fn new_files_never_replace_others() {
        let dir = std::env::temp_dir().join(format!("reseed-new-{}", std::process::id()));
        let target = dir.join("sub/a.AppImage");
        let mut content = b"\x7fELF\x02\x01\x01\0AI\x02".to_vec();
        content.resize(100, 0);

        let mut page = NewFile::create(&target).unwrap();
        page.write(b"<html>").unwrap();
        assert!(page.finish().is_err());

        let mut file = NewFile::create(&target).unwrap();
        file.write(&content[..5]).unwrap();
        file.write(&content[5..]).unwrap();
        file.finish().unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), content);
        let mode = std::fs::metadata(&target).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);

        assert!(NewFile::create(&target).is_err());
        assert_eq!(std::fs::read_dir(dir.join("sub")).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn matches_release_files() {
        assert!(glob("a-*-x86_64.AppImage", "a-1.2-x86_64.AppImage"));
        assert!(glob("F*x86_64*.AppImage", "F_1-Linux-x86_64-py.AppImage"));
        assert!(!glob("a-*-x86_64.AppImage", "a-1.2-aarch64.AppImage"));
        assert!(!glob("a.AppImage", "a.AppImage.zsync"));
        assert!(!glob("ab*b", "ab"));
    }
}
