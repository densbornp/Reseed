//! Debian, Ubuntu and their relatives.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use super::{Found, Listed, Owner, debian_arch, regex, version};
use crate::scan::{ScanError, output};

const STATUS: &str = "${db:Status-Abbrev}\\t${Package}\\t${Architecture}\\t${Version}\\t${Homepage}\\t${binary:Summary}\\n";

pub async fn list() -> Result<Vec<Listed>, ScanError> {
    let (manual, installed) = tokio::try_join!(
        output("apt-mark", &["showmanual"], false),
        output("dpkg-query", &["-W", "-f", STATUS], false),
    )?;
    let names: Vec<&str> = manual.lines().map(str::trim).collect();
    let mut args = vec!["policy"];
    args.extend(&names);
    let policy = if names.is_empty() {
        Vec::new()
    } else {
        parse_policy(&output("apt-cache", &args, false).await?)
    };
    Ok(join(&names, &parse_status(&installed), &policy))
}

/// Installed packages, without the repository.
fn parse_status(text: &str) -> Vec<Listed> {
    text.lines()
        .filter_map(|l| {
            let mut fields = l.splitn(6, '\t');
            // The second letter is the state; "rc" means that only settings are left.
            let status = fields.next()?;
            let (name, arch, full, url, summary) = (
                fields.next()?,
                fields.next()?,
                fields.next()?,
                fields.next()?,
                fields.next()?,
            );
            (status.as_bytes().get(1) == Some(&b'i')).then(|| Listed {
                name: name.into(),
                arch: arch.into(),
                version: version(full).into(),
                repo: None,
                summary: summary.into(),
                url: url.into(),
            })
        })
        .collect()
}

/// `manual` contains names, with ":arch" for foreign architectures.
fn join(manual: &[&str], installed: &[Listed], policy: &[Policy]) -> Vec<Listed> {
    let repos: HashMap<&str, &str> = policy
        .iter()
        .filter_map(|p| Some((p.name.as_str(), p.repo.as_deref()?)))
        .collect();
    let native = debian_arch(std::env::consts::ARCH);
    let manual: HashSet<&str> = manual.iter().copied().collect();
    installed
        .iter()
        .filter_map(|p| {
            let full = format!("{}:{}", p.name, p.arch);
            let is_foreign = p.arch != native && p.arch != "all";
            let key = if is_foreign { &full } else { &p.name };
            manual.contains(key.as_str()).then(|| Listed {
                repo: repos.get(key.as_str()).map(ToString::to_string),
                ..p.clone()
            })
        })
        .collect()
}

#[derive(Debug, PartialEq, Eq)]
struct Policy {
    name: String,
    available: bool,
    repo: Option<String>,
}

/// Reads `apt-cache policy <packages>`.
fn parse_policy(text: &str) -> Vec<Policy> {
    let mut list: Vec<Policy> = Vec::new();
    for line in text.lines() {
        if !line.starts_with(' ') {
            if let Some(name) = line.strip_suffix(':') {
                list.push(Policy {
                    name: name.into(),
                    available: false,
                    repo: None,
                });
            }
            continue;
        }
        let Some(current) = list.last_mut() else {
            continue;
        };
        // Installed packages always have a candidate, even without a repository. So only
        // versions with an address count.
        if let Some(repo) = repo(line) {
            current.available = true;
            current.repo.get_or_insert(repo);
        }
    }
    list
}

/// "500 http://deb.debian.org/debian stable/main amd64 Packages" → "deb.debian.org/debian"
fn repo(line: &str) -> Option<String> {
    let url = line.split_whitespace().nth(1)?;
    let (_, address) = url.split_once("://").or_else(|| url.split_once(":/"))?;
    Some(address.trim_end_matches('/').to_string())
}

pub async fn repos() -> Result<HashSet<String>, ScanError> {
    let text = output("apt-cache", &["policy"], false).await?;
    Ok(text.lines().filter_map(repo).collect())
}

pub async fn offers(packages: &[(String, Option<String>)]) -> Result<Vec<Found>, ScanError> {
    let names: Vec<String> = packages
        .iter()
        .map(|(name, arch)| match arch {
            Some(arch) => format!("{name}:{arch}"),
            None => name.clone(),
        })
        .collect();
    let mut args = vec!["policy"];
    args.extend(names.iter().map(String::as_str));
    let policy = parse_policy(&output("apt-cache", &args, false).await?);
    let native = debian_arch(std::env::consts::ARCH);
    Ok(policy
        .into_iter()
        .filter(|p| p.available)
        .map(|p| {
            let (name, arch) = p.name.split_once(':').unwrap_or((&p.name, native));
            Found {
                name: name.into(),
                arch: arch.into(),
                summary: String::new(),
            }
        })
        .collect())
}

pub async fn search(words: &[String]) -> Result<Vec<Found>, ScanError> {
    let args = ["search", "--names-only", &regex(words)];
    let text = output("apt-cache", &args, false).await?;
    Ok(text
        .lines()
        .filter_map(|l| l.split_once(" - "))
        .map(|(name, summary)| Found {
            name: name.into(),
            arch: debian_arch(std::env::consts::ARCH).into(),
            summary: summary.into(),
        })
        .collect())
}

pub async fn installed() -> Result<HashSet<String>, ScanError> {
    let text = output("dpkg-query", &["-W", "-f", STATUS], false).await?;
    let packages = parse_status(&text).into_iter();
    Ok(packages.map(|p| format!("{}.{}", p.name, p.arch)).collect())
}

pub async fn owners(files: &[&str]) -> Result<HashMap<PathBuf, Owner>, ScanError> {
    let mut args = vec!["-S"];
    args.extend(files);
    // Reports an error if any file belongs to no package, which is normal here.
    Ok(parse_owners(&output("dpkg-query", &args, true).await?))
}

/// Lines like "vim, vim:i386: /path"
fn parse_owners(text: &str) -> HashMap<PathBuf, Owner> {
    text.lines()
        .filter(|l| !l.starts_with("diversion by"))
        .filter_map(|l| {
            let (packages, file) = l.split_once(": /")?;
            let first = packages.split(", ").next()?;
            let (name, arch) = match first.split_once(':') {
                Some((name, arch)) => (name, Some(arch.to_string())),
                None => (first, None),
            };
            Some((format!("/{file}").into(), (name.into(), arch)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const POLICY: &str = "\
htop:
  Installed: 3.4.1-5
  Candidate: 3.4.1-5
  Version table:
 *** 3.4.1-5 500
        500 http://deb.debian.org/debian stable/main amd64 Packages
        100 /var/lib/dpkg/status
mail-transport-agent:
  Installed: (none)
  Candidate: (none)
  Version table:
local:
  Installed: 1
  Candidate: 1
  Version table:
 *** 1 100
        100 /var/lib/dpkg/status
libc6:i386:
  Installed: (none)
  Candidate: 2.41
  Version table:
     2.41 500
        500 https://deb.debian.org/debian/ stable/main i386 Packages
";

    #[test]
    fn reads_where_packages_come_from() {
        let list = parse_policy(POLICY);
        let available: Vec<_> = list
            .iter()
            .filter(|p| p.available)
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(available, ["htop", "libc6:i386"]);
        assert_eq!(list[0].repo.as_deref(), Some("deb.debian.org/debian"));
        assert_eq!(list[3].repo.as_deref(), Some("deb.debian.org/debian"));
        assert_eq!(list[2].repo, None);
    }

    #[test]
    fn lists_only_what_was_asked_for() {
        let native = debian_arch(std::env::consts::ARCH);
        let status = format!(
            "ii \thtop\t{native}\t3.4.1-5\thttps://htop.dev/\tprocess viewer\n\
             ii \tlibc6\t{native}\t2.41-1\t\tC library\n\
             ii \tlocal\tall\t1:1-1\t\tMine\n\
             rc \tremoved\tall\t1\t\tGone\n"
        );
        let installed = parse_status(&status);
        let manual = ["htop", "local", "removed"];
        let list = join(&manual, &installed, &parse_policy(POLICY));
        let short: Vec<_> = list
            .iter()
            .map(|p| (p.name.as_str(), p.version.as_str(), p.repo.is_some()))
            .collect();
        assert_eq!(short, [("htop", "3.4.1", true), ("local", "1", false)]);
        assert_eq!(list[0].url, "https://htop.dev/");
        assert_eq!(list[0].summary, "process viewer");
    }

    #[test]
    fn finds_owners() {
        let owners = parse_owners(
            "xterm: /usr/share/applications/debian-xterm.desktop\n\
             liba:amd64, liba:i386: /b.desktop\n\
             diversion by x from: /c.desktop\n",
        );
        assert_eq!(owners.len(), 2);
        assert_eq!(
            owners[&PathBuf::from("/b.desktop")],
            ("liba".into(), Some("amd64".into()))
        );
    }
}
