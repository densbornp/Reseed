//! Finds out which programs of a backup can be installed here, and plans how.
//! Nothing in this module changes the system.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::backup::{Backup, Entry, Kind};
use crate::compare::same_manager;
use crate::scan::{ScanError, output};
use crate::system::{self, Manager, System};

/// How a missing program can be installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// "name.arch", known to the package manager.
    Package(String),
    Flatpak {
        scope: Scope,
        remote: String,
        /// "app/ID/arch/branch"
        reference: String,
        /// Flathub has to be set up first.
        add_flathub: bool,
    },
    AppImage {
        file_name: String,
        sha256: String,
        from: AppImageSource,
    },
    Unavailable(Reason),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Scope {
    System,
    User,
}

impl Scope {
    pub(crate) fn flag(self) -> &'static str {
        match self {
            Self::System => "--system",
            Self::User => "--user",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppImageSource {
    /// Path inside the backup archive.
    Backup(String),
    Url(String),
    GitHub {
        owner: String,
        repo: String,
        tag: String,
        /// File name with `*` as placeholder.
        pattern: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// The package repository it came from is not set up here.
    NeedsRepo(String),
    /// URL of a Flatpak remote that is not set up here.
    NeedsRemote(String),
    NeedsFlatpak,
    NotFound,
    /// Nobody knows where it came from.
    NoSource,
    /// The backup is from a system with another package manager.
    OtherManager,
}

impl Reason {
    /// A few words for a label.
    pub fn label(&self) -> &'static str {
        match self {
            Self::NeedsRepo(_) => "Needs repo",
            Self::NeedsRemote(_) => "Needs remote",
            Self::NeedsFlatpak => "Needs Flatpak",
            Self::NotFound => "Not found",
            Self::NoSource => "By hand",
            Self::OtherManager => "Other system",
        }
    }

    pub fn explain(&self) -> String {
        match self {
            Self::NeedsRepo(repo) => format!("Set up the repository {repo} first, then rescan."),
            Self::NeedsRemote(url) => {
                format!("Set up the Flatpak remote {url} first, then rescan.")
            }
            Self::NeedsFlatpak => "Install Flatpak first, then rescan.".into(),
            Self::NotFound => "It is no longer available from its source.".into(),
            Self::NoSource => "Its download source is unknown. Install it by hand.".into(),
            Self::OtherManager => {
                "System packages can only be restored on the same family of distributions.".into()
            }
        }
    }
}

/// Checks the entries at `missing` and returns what can be done, by index.
pub async fn check(
    backup: &Backup,
    missing: &[usize],
    system: &System,
) -> Result<HashMap<usize, Action>, ScanError> {
    let entries: Vec<(usize, &Entry)> = missing
        .iter()
        .filter_map(|i| Some((*i, backup.programs.get(*i)?)))
        .collect();
    let same = same_manager(backup.system.manager, system.manager);
    let (packages, flatpak) = tokio::join!(packages(&entries, same, system), flatpaks(&entries));
    let (packages, flatpak) = (packages?, flatpak?);
    Ok(entries
        .into_iter()
        .map(|(i, entry)| (i, action(entry, &packages, &flatpak)))
        .collect())
}

/// What the package manager offers.
#[derive(Debug, Default)]
struct Packages {
    /// Same package manager as in the backup, and supported.
    usable: bool,
    /// "name.arch"
    available: HashSet<String>,
    repos: HashSet<String>,
}

async fn packages(
    entries: &[(usize, &Entry)],
    same: bool,
    system: &System,
) -> Result<Packages, ScanError> {
    if !same || system.manager != Some(Manager::Dnf) {
        return Ok(Packages::default());
    }
    let names: Vec<String> = entries
        .iter()
        .filter_map(|(_, e)| match &e.kind {
            Kind::Native { package, arch, .. } => Some(format!("{package}.{arch}")),
            _ => None,
        })
        .collect();
    if names.is_empty() {
        return Ok(Packages {
            usable: true,
            ..Packages::default()
        });
    }
    let mut query = vec![
        "-q",
        "repoquery",
        "--available",
        "--qf",
        "%{name}.%{arch}\\n",
    ];
    query.extend(names.iter().map(String::as_str));
    let (available, repos) = tokio::join!(
        output("dnf", &query, false),
        output("dnf", &["-q", "repo", "list", "--enabled"], false),
    );
    let words = |text: String| {
        let first = text.lines().filter_map(|l| l.split_whitespace().next());
        first.map(str::to_string).collect()
    };
    Ok(Packages {
        usable: true,
        available: words(available?),
        repos: words(repos?),
    })
}

#[derive(Debug, Default)]
struct Flatpaks {
    installed: bool,
    /// Remotes that are set up: (scope, URL) → name.
    remotes: HashMap<(Scope, String), String>,
    /// What the remotes offer. Missing if a remote could not be asked.
    offers: HashMap<(Scope, String), HashSet<String>>,
}

async fn flatpaks(entries: &[(usize, &Entry)]) -> Result<Flatpaks, ScanError> {
    let wanted: HashSet<(Scope, String)> = entries
        .iter()
        .filter_map(|(_, e)| match &e.kind {
            Kind::Flatpak {
                installation,
                remote_url: Some(url),
                ..
            } => Some((scope(installation), normalize(url))),
            _ => None,
        })
        .collect();
    let list = output("flatpak", &["remotes", "--columns=name,url,options"], false).await;
    let remotes = match list {
        Ok(text) => parse_remotes(&text),
        Err(ScanError::NotInstalled) => return Ok(Flatpaks::default()),
        Err(e) => return Err(e),
    };
    let mut offers = HashMap::new();
    for key in wanted {
        let Some(name) = remotes.get(&key) else {
            continue;
        };
        let args = [
            "remote-ls",
            key.0.flag(),
            "--app",
            "--columns=application,arch,branch",
            name,
        ];
        // Offline or a broken remote: let the installation report the details.
        if let Ok(text) = output("flatpak", &args, false).await {
            offers.insert(key, parse_offers(&text));
        }
    }
    Ok(Flatpaks {
        installed: true,
        remotes,
        offers,
    })
}

fn parse_remotes(text: &str) -> HashMap<(Scope, String), String> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split('\t').map(str::trim);
            let (name, url, options) = (fields.next()?, fields.next()?, fields.next()?);
            let scope = match options.split(',').next()? {
                "user" => Scope::User,
                "system" => Scope::System,
                _ => return None,
            };
            Some(((scope, normalize(url)), name.to_string()))
        })
        .collect()
}

fn parse_offers(text: &str) -> HashSet<String> {
    text.lines()
        .map(|l| format!("app/{}", l.split('\t').collect::<Vec<_>>().join("/")))
        .collect()
}

fn normalize(url: &str) -> String {
    url.trim_end_matches('/').to_string()
}

/// Custom installations only exist on the system they were set up on.
fn scope(installation: &str) -> Scope {
    if installation == "user" {
        Scope::User
    } else {
        Scope::System
    }
}

const FLATHUB: &str = "https://dl.flathub.org/repo";
/// Contains Flathub's signing key.
const FLATHUB_FILE: &str = "https://dl.flathub.org/repo/flathub.flatpakrepo";

fn action(entry: &Entry, packages: &Packages, flatpaks: &Flatpaks) -> Action {
    match &entry.kind {
        Kind::Native {
            package,
            arch,
            repo,
        } => {
            let id = format!("{package}.{arch}");
            if !packages.usable {
                Action::Unavailable(Reason::OtherManager)
            } else if packages.available.contains(&id) {
                Action::Package(id)
            } else {
                Action::Unavailable(match repo {
                    None => Reason::NoSource,
                    Some(repo) if !packages.repos.contains(repo) => Reason::NeedsRepo(repo.clone()),
                    Some(_) => Reason::NotFound,
                })
            }
        }
        Kind::Flatpak {
            app_id,
            branch,
            arch,
            remote_url,
            installation,
            ..
        } => {
            let Some(url) = remote_url.as_deref().map(normalize) else {
                return Action::Unavailable(Reason::NoSource);
            };
            if !flatpaks.installed {
                return Action::Unavailable(Reason::NeedsFlatpak);
            }
            let scope = scope(installation);
            let reference = format!("app/{app_id}/{arch}/{branch}");
            let is_flathub = url == FLATHUB;
            let key = (scope, url);
            match flatpaks.remotes.get(&key) {
                Some(remote) => {
                    let offered = flatpaks.offers.get(&key);
                    if offered.is_some_and(|o| !o.contains(&reference)) {
                        return Action::Unavailable(Reason::NotFound);
                    }
                    Action::Flatpak {
                        scope,
                        remote: remote.clone(),
                        reference,
                        add_flathub: false,
                    }
                }
                None if is_flathub => Action::Flatpak {
                    scope,
                    remote: "flathub".into(),
                    reference,
                    add_flathub: true,
                },
                None => Action::Unavailable(Reason::NeedsRemote(key.1)),
            }
        }
        Kind::AppImage {
            file_name,
            sha256,
            update_info,
            link,
            included,
            ..
        } => {
            let from = included
                .clone()
                .map(AppImageSource::Backup)
                .or_else(|| update_info.as_deref().and_then(update_source))
                .or_else(|| link.clone().map(AppImageSource::Url));
            match from {
                Some(from) => Action::AppImage {
                    file_name: file_name.clone(),
                    sha256: sha256.to_lowercase(),
                    from,
                },
                None => Action::Unavailable(Reason::NoSource),
            }
        }
    }
}

/// Where the update information of an AppImage says the newest version is.
fn update_source(info: &str) -> Option<AppImageSource> {
    let fields: Vec<&str> = info.split('|').collect();
    match fields.as_slice() {
        ["zsync", url] => {
            // The AppImage lies next to its .zsync file, possibly with a query after it.
            let (path, query) = url
                .split_once('?')
                .map_or((*url, None), |(p, q)| (p, Some(q)));
            let path = path.strip_suffix(".zsync")?;
            let url = query.map_or_else(|| path.to_string(), |q| format!("{path}?{q}"));
            crate::backup::is_link(&url).then_some(AppImageSource::Url(url))
        }
        ["gh-releases-zsync", owner, repo, tag, pattern] => {
            // These become part of a web address.
            let word = |s: &str| {
                !matches!(s, "" | "." | "..")
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || "._-+".contains(c))
            };
            [owner, repo, tag]
                .iter()
                .all(|s| word(s))
                .then(|| AppImageSource::GitHub {
                    owner: owner.to_string(),
                    repo: repo.to_string(),
                    tag: tag.to_string(),
                    pattern: pattern
                        .strip_suffix(".zsync")
                        .unwrap_or(pattern)
                        .to_string(),
                })
        }
        _ => None,
    }
}

/// One part of the installation. They run one after another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub title: String,
    pub work: Work,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Work {
    Command {
        program: String,
        args: Vec<String>,
        /// Runs with root rights, so it can't be stopped halfway.
        root: bool,
    },
    AppImage {
        from: AppImageSource,
        sha256: String,
        target: PathBuf,
    },
}

impl Step {
    /// The exact command, or what happens instead.
    pub fn describe(&self) -> String {
        match &self.work {
            Work::Command { program, args, .. } => std::iter::once(program)
                .chain(args)
                .map(|w| quote(w))
                .collect::<Vec<_>>()
                .join(" "),
            Work::AppImage { from, target, .. } => {
                let target = target.display();
                match from {
                    AppImageSource::Backup(_) => format!("Unpack from the backup to {target}"),
                    AppImageSource::Url(url) => format!("Download {url} to {target}"),
                    AppImageSource::GitHub {
                        owner,
                        repo,
                        tag,
                        pattern,
                    } => format!(
                        "Download {pattern} ({tag} release) from github.com/{owner}/{repo} to {target}"
                    ),
                }
            }
        }
    }
}

fn quote(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./:=+~@%,".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// Folder that restored AppImages go to.
pub fn appimage_folder() -> PathBuf {
    let home = system::home().unwrap_or_else(|| "/".into());
    let applications = home.join("Applications");
    let appimages = home.join("AppImages");
    if !appimages.is_dir() && applications.is_dir() {
        applications
    } else {
        appimages
    }
}

/// Turns actions into steps. `name` and action come from the chosen entries.
pub fn plan(chosen: &[(&str, &Action)], folder: &Path) -> Vec<Step> {
    let mut packages = Vec::new();
    let mut remotes = BTreeMap::new();
    let mut flatpaks = Vec::new();
    let mut appimages = Vec::new();
    for (name, action) in chosen {
        match action {
            Action::Package(id) => packages.push(id.clone()),
            Action::Flatpak {
                scope,
                remote,
                reference,
                add_flathub,
            } => {
                if *add_flathub {
                    remotes.insert(*scope, add_flathub_step(*scope));
                }
                let args = [
                    "install",
                    scope.flag(),
                    "--noninteractive",
                    "--assumeyes",
                    remote,
                    reference,
                ];
                flatpaks.push(command(format!("Install {name}"), "flatpak", &args));
            }
            Action::AppImage {
                file_name,
                sha256,
                from,
            } => appimages.push(Step {
                title: format!("Get {name}"),
                work: Work::AppImage {
                    from: from.clone(),
                    sha256: sha256.clone(),
                    target: folder.join(file_name),
                },
            }),
            Action::Unavailable(_) => {}
        }
    }
    let mut steps = Vec::new();
    if !packages.is_empty() {
        steps.push(dnf_step(packages, is_root()));
    }
    steps.extend(remotes.into_values());
    steps.extend(flatpaks);
    steps.extend(appimages);
    steps
}

fn command(title: String, program: &str, args: &[&str]) -> Step {
    Step {
        title,
        work: Work::Command {
            program: program.into(),
            args: args.iter().map(ToString::to_string).collect(),
            root: false,
        },
    }
}

fn add_flathub_step(scope: Scope) -> Step {
    let args = [
        "remote-add",
        scope.flag(),
        "--if-not-exists",
        "flathub",
        FLATHUB_FILE,
    ];
    command("Set up Flathub".into(), "flatpak", &args)
}

/// All packages in one go, so the password is only needed once.
fn dnf_step(packages: Vec<String>, is_root: bool) -> Step {
    let count = packages.len();
    // One package with a conflict must not stop all others.
    let mut args: Vec<String> = [
        "install",
        "--assumeyes",
        "--skip-broken",
        "--skip-unavailable",
    ]
    .map(String::from)
    .into();
    args.extend(packages);
    let mut program = "dnf".to_string();
    if !is_root {
        // pkexec needs the full path to show and check the right program.
        args.insert(0, "/usr/bin/dnf".into());
        program = "pkexec".into();
    }
    Step {
        title: format!(
            "Install {count} system {}",
            if count == 1 { "package" } else { "packages" }
        ),
        work: Work::Command {
            program,
            args,
            root: true,
        },
    }
}

fn is_root() -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").is_ok_and(|m| m.uid() == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: Kind) -> Entry {
        Entry {
            name: "X".into(),
            summary: String::new(),
            version: String::new(),
            app: true,
            kind,
        }
    }

    #[test]
    fn packages_need_an_exact_match() {
        let packages = Packages {
            usable: true,
            available: ["vim.x86_64".to_string()].into(),
            repos: ["fedora".to_string()].into(),
        };
        let check = |name: &str, repo: Option<&str>, packages: &Packages| {
            let kind = Kind::Native {
                package: name.into(),
                arch: "x86_64".into(),
                repo: repo.map(String::from),
            };
            action(&entry(kind), packages, &Flatpaks::default())
        };
        let no = Action::Unavailable;
        assert_eq!(
            check("vim", Some("updates"), &packages),
            Action::Package("vim.x86_64".into())
        );
        assert_eq!(
            check("old", Some("fedora"), &packages),
            no(Reason::NotFound)
        );
        assert_eq!(
            check("brave", Some("brave"), &packages),
            no(Reason::NeedsRepo("brave".into()))
        );
        assert_eq!(check("local", None, &packages), no(Reason::NoSource));
        assert_eq!(
            check("vim", None, &Packages::default()),
            no(Reason::OtherManager)
        );
    }

    #[test]
    fn flatpaks_use_the_matching_remote() {
        let mut here = Flatpaks {
            installed: true,
            remotes: parse_remotes(
                "hub\thttps://dl.flathub.org/repo/\tuser\nfedora\toci+https://x\tsystem,oci\n",
            ),
            offers: HashMap::new(),
        };
        let check = |id: &str, url: Option<&str>, installation: &str, here: &Flatpaks| {
            let kind = Kind::Flatpak {
                app_id: id.into(),
                branch: "stable".into(),
                arch: "x86_64".into(),
                remote: "flathub".into(),
                remote_url: url.map(String::from),
                installation: installation.into(),
            };
            action(&entry(kind), &Packages::default(), here)
        };
        let hub = Some("https://dl.flathub.org/repo/");
        let flatpak = |scope, remote: &str, add_flathub| Action::Flatpak {
            scope,
            remote: remote.into(),
            reference: "app/org.A/x86_64/stable".into(),
            add_flathub,
        };
        assert_eq!(
            check("org.A", hub, "user", &here),
            flatpak(Scope::User, "hub", false)
        );
        assert_eq!(
            check("org.A", hub, "system", &here),
            flatpak(Scope::System, "flathub", true)
        );
        assert_eq!(
            check("org.A", Some("https://other.example/"), "user", &here),
            Action::Unavailable(Reason::NeedsRemote("https://other.example".into()))
        );
        assert_eq!(
            check("org.A", None, "user", &here),
            Action::Unavailable(Reason::NoSource)
        );
        here.offers.insert(
            (Scope::User, FLATHUB.into()),
            parse_offers("org.A\tx86_64\tstable\n"),
        );
        assert_eq!(
            check("org.A", hub, "user", &here),
            flatpak(Scope::User, "hub", false)
        );
        assert_eq!(
            check("org.Gone", hub, "user", &here),
            Action::Unavailable(Reason::NotFound)
        );
    }

    #[test]
    fn understands_update_information() {
        assert_eq!(
            update_source("zsync|https://a.example/x/App.AppImage.zsync?job=a:b"),
            Some(AppImageSource::Url(
                "https://a.example/x/App.AppImage?job=a:b".into()
            ))
        );
        assert_eq!(
            update_source("gh-releases-zsync|neovim|neovim|nightly|nvim-*.appimage.zsync"),
            Some(AppImageSource::GitHub {
                owner: "neovim".into(),
                repo: "neovim".into(),
                tag: "nightly".into(),
                pattern: "nvim-*.appimage".into(),
            })
        );
        assert_eq!(update_source("gh-releases-zsync|a/../b|c|latest|x"), None);
        assert_eq!(update_source("gh-releases-zsync|..|c|latest|x"), None);
        assert_eq!(update_source("zsync|file:///etc/passwd.zsync"), None);
        assert_eq!(update_source("pling-v1-zsync|1|x"), None);
    }

    #[test]
    fn plans_steps_in_order() {
        let flatpak = Action::Flatpak {
            scope: Scope::User,
            remote: "flathub".into(),
            reference: "app/org.A/x86_64/stable".into(),
            add_flathub: true,
        };
        let appimage = Action::AppImage {
            file_name: "My App.AppImage".into(),
            sha256: String::new(),
            from: AppImageSource::Backup("appimages/a".into()),
        };
        let gone = Action::Unavailable(Reason::NotFound);
        let steps = plan(
            &[
                ("App", &appimage),
                ("A", &flatpak),
                ("B", &flatpak),
                ("C", &gone),
            ],
            Path::new("/apps"),
        );
        let text: Vec<_> = steps.iter().map(Step::describe).collect();
        assert_eq!(
            text,
            [
                "flatpak remote-add --user --if-not-exists flathub \
                 https://dl.flathub.org/repo/flathub.flatpakrepo",
                "flatpak install --user --noninteractive --assumeyes flathub app/org.A/x86_64/stable",
                "flatpak install --user --noninteractive --assumeyes flathub app/org.A/x86_64/stable",
                "Unpack from the backup to /apps/My App.AppImage",
            ]
        );
        assert_eq!(
            dnf_step(vec!["vim.x86_64".into()], false).describe(),
            "pkexec /usr/bin/dnf install --assumeyes --skip-broken --skip-unavailable vim.x86_64"
        );
    }

    #[test]
    fn quotes_like_a_shell() {
        assert_eq!(quote("a-b.c"), "a-b.c");
        assert_eq!(quote("a b"), "'a b'");
        assert_eq!(quote("it's"), r"'it'\''s'");
    }
}
