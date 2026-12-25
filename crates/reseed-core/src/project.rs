//! Finds the web page of a project, if possible the one with its source code. Everything
//! comes from what is installed; nothing is looked up on the internet.

use std::io::Read;
use std::path::{Path, PathBuf};

use crate::backup::is_link;
use crate::restore::{AppImageSource, update_source};

/// Descriptions are a few hundred kilobytes at most.
pub(crate) const MAX: u64 = 4 * 1024 * 1024;

/// The part of an app's description (AppStream) that matters here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Component {
    /// File names of its menu entries.
    pub entries: Vec<String>,
    /// Type and address.
    pub urls: Vec<(String, String)>,
}

/// Reads a description, or a list of them.
pub(crate) fn parse(xml: &str) -> Vec<Component> {
    let Ok(document) = roxmltree::Document::parse(xml) else {
        return Vec::new();
    };
    document
        .descendants()
        .filter(|n| n.has_tag_name("component"))
        .map(|component| {
            let mut result = Component::default();
            for node in component.children() {
                let text = node.text().unwrap_or_default().trim();
                let kind = node.attribute("type").unwrap_or_default();
                match node.tag_name().name() {
                    // Older ones contain the extension.
                    "id" if text.ends_with(".desktop") => result.entries.push(text.into()),
                    "id" => result.entries.push(format!("{text}.desktop")),
                    "launchable" if kind == "desktop-id" => result.entries.push(text.into()),
                    "url" => result.urls.push((kind.into(), text.into())),
                    _ => {}
                }
            }
            result
        })
        .collect()
}

/// Reads all descriptions directly inside these folders. Missing ones are skipped.
pub(crate) fn read_folders(folders: &[PathBuf]) -> Vec<Component> {
    let mut files: Vec<PathBuf> = folders
        .iter()
        .filter_map(|f| std::fs::read_dir(f).ok())
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    files.sort();
    let texts = files.iter().filter_map(|f| read_file(f));
    texts.flat_map(|t| parse(&t)).collect()
}

fn read_file(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    // Checked before opening: opening a named pipe would block.
    if !path.is_file() {
        return None;
    }
    let open = || std::fs::File::open(path).ok();
    let mut text = Vec::new();
    if name.ends_with(".xml") {
        open()?.take(MAX).read_to_end(&mut text).ok()?;
    } else if name.ends_with(".xml.gz") {
        let file = flate2::read::GzDecoder::new(open()?);
        file.take(MAX).read_to_end(&mut text).ok()?;
    } else {
        return None;
    }
    Some(String::from_utf8_lossy(&text).into_owned())
}

/// The addresses of the app with this menu entry. If there is only one description, it is
/// the right one in any case.
pub(crate) fn choose<'a>(
    components: &'a [Component],
    entry: &str,
) -> Option<&'a [(String, String)]> {
    let named = components
        .iter()
        // Some apps have two, one of them without addresses.
        .find(|c| !c.urls.is_empty() && c.entries.iter().any(|e| e == entry));
    let only = || match components {
        [only] => Some(only),
        _ => None,
    };
    Some(&named.or_else(only)?.urls)
}

/// The best address from a description and the web page the package names, which can be
/// empty: the source code if possible, otherwise the web page of the project.
pub(crate) fn best(urls: &[(String, String)], package: &str) -> Option<String> {
    let of = |kind: &'static str| {
        let urls = urls.iter().filter(move |(k, _)| k == kind);
        urls.map(|(_, url)| url.as_str())
    };
    let home = || of("homepage").chain([package]);
    // Bug trackers and help pages are often part of the page with the source code.
    let others = urls
        .iter()
        .filter(|(kind, _)| !matches!(kind.as_str(), "donation" | "translate"))
        .map(|(_, url)| url.as_str());
    of("vcs-browser")
        .chain(home())
        .chain(others)
        .find_map(repository)
        .or_else(|| {
            let pages = of("vcs-browser").chain(home());
            pages.filter(|u| is_link(u)).map(String::from).next()
        })
}

/// The project an AppImage gets its updates from.
pub(crate) fn from_update_info(info: &str) -> Option<String> {
    match update_source(info)? {
        AppImageSource::GitHub { owner, repo, .. } => {
            Some(format!("https://github.com/{owner}/{repo}"))
        }
        AppImageSource::Url(url) => repository(&url),
        AppImageSource::Backup(_) => None,
    }
}

/// The main page of the repository that an address on a known code host belongs to:
/// "https://github.com/a/b/issues" → "https://github.com/a/b"
pub(crate) fn repository(url: &str) -> Option<String> {
    if !is_link(url) {
        return None;
    }
    let (_, address) = url.split_once("://")?;
    let address = address.split(['?', '#']).next()?;
    let mut parts = address.split('/').filter(|p| !p.is_empty());
    let host = parts.next()?.to_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let path: Vec<&str> = match host {
        "github.com" | "codeberg.org" | "bitbucket.org" => parts.take(2).collect(),
        // Projects can be in nested groups there.
        _ if host == "invent.kde.org" || host.starts_with("gitlab.") => {
            let pages = [
                "-",
                "issues",
                "tree",
                "blob",
                "wikis",
                "releases",
                "boards",
                "merge_requests",
            ];
            parts.take_while(|p| !pages.contains(p)).collect()
        }
        _ => return None,
    };
    // Pages about something else, and packaging instead of the program itself.
    let not_owners = [
        "sponsors",
        "orgs",
        "users",
        "groups",
        "apps",
        "topics",
        "features",
        "marketplace",
        "flathub",
    ];
    if path.len() < 2 || not_owners.contains(&path[0].to_lowercase().as_str()) {
        return None;
    }
    let path = path.join("/");
    let path = path.strip_suffix(".git").unwrap_or(&path);
    Some(format!("https://{host}/{path}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_repository() {
        let is = |url: &str, expected: Option<&str>| {
            assert_eq!(repository(url).as_deref(), expected, "{url}");
        };
        is(
            "http://www.GitHub.com/a/b.git",
            Some("https://github.com/a/b"),
        );
        is(
            "https://github.com/a/b/issues?q=x#y",
            Some("https://github.com/a/b"),
        );
        is(
            "https://gitlab.gnome.org/World/x/y/-/issues",
            Some("https://gitlab.gnome.org/World/x/y"),
        );
        is(
            "https://invent.kde.org/utilities/kate/",
            Some("https://invent.kde.org/utilities/kate"),
        );
        is("https://github.com/a", None);
        is("https://github.com/sponsors/a", None);
        is("https://github.com/flathub/org.a.B", None);
        is("https://github.com@evil.org/a/b", None);
        is("https://evil.org/github.com/a/b", None);
        is("https://kde.org/a/b", None);
        is("ssh://github.com/a/b", None);
        is("", None);
    }

    #[test]
    fn prefers_source_code() {
        let best = |urls: &[(&str, &str)], package: &str| {
            let urls: Vec<_> = urls
                .iter()
                .map(|(k, u)| (k.to_string(), u.to_string()))
                .collect();
            super::best(&urls, package).unwrap_or_default()
        };
        let home = ("homepage", "https://a.org");
        assert_eq!(
            best(&[home, ("bugtracker", "https://github.com/a/b/issues")], ""),
            "https://github.com/a/b"
        );
        assert_eq!(
            best(&[home, ("vcs-browser", "https://git.a.org/x")], ""),
            "https://git.a.org/x"
        );
        assert_eq!(
            best(&[home, ("donation", "https://github.com/x/y")], ""),
            "https://a.org"
        );
        assert_eq!(
            best(&[home], "https://github.com/a/b"),
            "https://github.com/a/b"
        );
        assert_eq!(best(&[], "https://b.org"), "https://b.org");
        assert_eq!(best(&[("homepage", "file:///x")], "(none)"), "");
    }

    #[test]
    fn reads_descriptions() {
        let list = parse(
            "<?xml version='1.0'?><components><component><id>a.desktop</id>\
             <url type='homepage'> https://a.org </url></component>\
             <component type='desktop'><id>org.b</id><launchable type='desktop-id'>b.desktop\
             </launchable><url type='help'>https://b.org</url></component></components>",
        );
        assert_eq!(list[0].entries, ["a.desktop"]);
        assert_eq!(list[1].entries, ["org.b.desktop", "b.desktop"]);
        assert_eq!(choose(&list, "a.desktop").unwrap()[0].1, "https://a.org");
        assert!(choose(&list, "c.desktop").is_none());
        assert!(choose(&list[..1], "c.desktop").is_some());
        // Entities could blow up the text.
        assert!(parse("<!DOCTYPE a [<!ENTITY b 'c'>]><component/>").is_empty());
        assert!(parse("<component>").is_empty());
    }

    #[test]
    fn reads_update_information() {
        let info = "gh-releases-zsync|a|b|latest|c*.zsync";
        assert_eq!(
            from_update_info(info).as_deref(),
            Some("https://github.com/a/b")
        );
        assert_eq!(from_update_info("zsync|https://a.org/b.zsync"), None);
    }
}
