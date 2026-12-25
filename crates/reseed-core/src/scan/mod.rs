//! Lists installed programs, one module per source.

pub mod appimage;
mod flatpak;
mod native;

use std::collections::HashSet;
use std::path::PathBuf;
use std::process::Stdio;

use tokio::process::Command;

use crate::model::{Program, Source, sort};
use crate::system::System;

#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum ScanError {
    /// The source doesn't exist on this system. Not a failure.
    #[error("not installed")]
    NotInstalled,
    #[error("The system packages of this distribution are not supported")]
    Unsupported,
    #[error("{0}")]
    Failed(String),
}

/// `folders`: where else to look for AppImages.
pub async fn scan(
    source: Source,
    system: &System,
    folders: Vec<PathBuf>,
) -> Result<Vec<Program>, ScanError> {
    let mut programs = match source {
        Source::Native => match system.manager {
            Some(manager) => native::scan(manager).await,
            None => Err(ScanError::Unsupported),
        },
        Source::Flatpak => flatpak::scan().await,
        Source::AppImage => blocking(|| appimage::scan(folders)).await,
    }?;
    sort(&mut programs);
    Ok(programs)
}

/// "name.arch" of every installed system package, including automatic dependencies.
pub async fn installed_packages(system: &System) -> Result<HashSet<String>, ScanError> {
    match system.manager {
        Some(manager) => native::installed(manager).await,
        None => Err(ScanError::Unsupported),
    }
}

/// Runs file system work off the async threads.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ScanError> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| ScanError::Failed(e.to_string()))
}

/// Runs a command with untranslated output and returns what it printed.
/// `any_status` accepts a failing exit status, for tools that use it as a hint.
pub(crate) async fn output(
    program: &str,
    args: &[&str],
    any_status: bool,
) -> Result<String, ScanError> {
    let out = Command::new(program)
        .args(args)
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => ScanError::NotInstalled,
            _ => ScanError::Failed(format!("{program} could not be started: {e}")),
        })?;
    if !out.status.success() && !any_status {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let reason = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .map_or_else(|| out.status.to_string(), str::to_string);
        return Err(ScanError::Failed(format!("{program} failed: {reason}")));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
