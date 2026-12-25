//! Asks GitHub whether there is a newer version of Reseed.

use serde::Deserialize;

use crate::install::{client, web_error};

/// Web address of the project.
pub const PROJECT: &str = env!("CARGO_PKG_REPOSITORY");

/// The newest version, if it is newer than this one.
pub async fn newer() -> Result<Option<String>, String> {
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
    Ok(newer_than(env!("CARGO_PKG_VERSION"), &release.tag_name))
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
        assert!(parse(env!("CARGO_PKG_VERSION")).is_some());
        assert_eq!(
            page("0.3.0"),
            "https://github.com/densbornp/Reseed/releases/tag/v0.3.0"
        );
    }
}
