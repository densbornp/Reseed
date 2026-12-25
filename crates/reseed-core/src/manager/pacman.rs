//! Arch Linux and its relatives. Packages from the AUR have no repository.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use super::{Found, Listed, Owner, regex, version};
use crate::scan::{ScanError, output};

pub async fn list() -> Result<Vec<Listed>, ScanError> {
    // -Qe fails if there are no such packages.
    let (info, repos) = tokio::try_join!(
        output("pacman", &["-Qei"], true),
        output("pacman", &["-Sl"], true),
    )?;
    let repos: HashMap<&str, &str> = parse_repos(&repos).map(|(r, name)| (name, r)).collect();
    let mut list = parse_info(&info);
    for package in &mut list {
        package.repo = repos.get(package.name.as_str()).map(ToString::to_string);
    }
    Ok(list)
}

/// Reads `pacman -Qi`: one block of "Key : value" lines per package.
fn parse_info(text: &str) -> Vec<Listed> {
    let mut list: Vec<Listed> = Vec::new();
    for line in text.lines().filter(|l| !l.starts_with(' ')) {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if key.trim() == "Name" {
            list.push(Listed {
                name: value.into(),
                arch: String::new(),
                version: String::new(),
                repo: None,
                summary: String::new(),
                url: String::new(),
            });
        }
        let Some(package) = list.last_mut() else {
            continue;
        };
        match key.trim() {
            "Version" => package.version = version(value).into(),
            "Description" => package.summary = value.into(),
            "URL" => package.url = value.into(),
            "Architecture" => package.arch = value.into(),
            _ => {}
        }
    }
    list
}

/// (repository, package) from lines like "extra htop 3.5.3-1 [installed]"
fn parse_repos(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines().filter_map(|l| {
        let mut words = l.split_whitespace();
        Some((words.next()?, words.next()?))
    })
}

pub async fn repos() -> Result<HashSet<String>, ScanError> {
    let text = output("pacman", &["-Sl"], true).await?;
    Ok(parse_repos(&text).map(|(repo, _)| repo.into()).collect())
}

/// Everything there is; asking for single packages is not faster.
pub async fn offers() -> Result<Vec<Found>, ScanError> {
    let text = output("pacman", &["-Sl"], true).await?;
    let names = parse_repos(&text).map(|(_, name)| found(name, ""));
    Ok(names.collect())
}

fn found(name: &str, summary: &str) -> Found {
    Found {
        name: name.into(),
        // The repositories only contain packages for this computer.
        arch: std::env::consts::ARCH.into(),
        summary: summary.into(),
    }
}

pub async fn search(words: &[String]) -> Result<Vec<Found>, ScanError> {
    // Fails if nothing was found.
    let text = output("pacman", &["-Ss", &regex(words)], true).await?;
    Ok(parse_search(&text))
}

/// "extra/gimp 3.2.8-2", followed by an indented description.
fn parse_search(text: &str) -> Vec<Found> {
    let mut list: Vec<Found> = Vec::new();
    for line in text.lines() {
        if line.starts_with(' ') {
            if let Some(last) = list.last_mut() {
                last.summary = line.trim().into();
            }
        } else if let Some((_, rest)) = line.split_once('/') {
            list.push(found(rest.split(' ').next().unwrap_or_default(), ""));
        }
    }
    list
}

pub async fn installed() -> Result<HashSet<String>, ScanError> {
    let list = parse_info(&output("pacman", &["-Qi"], false).await?).into_iter();
    Ok(list.map(|p| format!("{}.{}", p.name, p.arch)).collect())
}

pub async fn owners(files: &[&str]) -> Result<HashMap<PathBuf, Owner>, ScanError> {
    let mut args = vec!["-Qo"];
    args.extend(files);
    // Reports an error if any file belongs to no package, which is normal here.
    Ok(parse_owners(&output("pacman", &args, true).await?))
}

/// "/path is owned by htop 3.5.3-1"
fn parse_owners(text: &str) -> HashMap<PathBuf, Owner> {
    text.lines()
        .filter_map(|l| {
            let (file, package) = l.rsplit_once(" is owned by ")?;
            let name = package.split(' ').next()?;
            Some((file.into(), (name.into(), None)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_package_information() {
        let list = parse_info(
            "Name            : htop\nVersion         : 3.5.3-1\n\
             Description     : Viewer: interactive\nURL             : https://htop.dev/\nArchitecture    : x86_64\n\
             Optional Deps   : lsof: show files\n                  strace: attach\n\n\
             Name            : base\nVersion         : 1:3-3\nArchitecture    : any\n",
        );
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].summary, "Viewer: interactive");
        assert_eq!(list[0].version, "3.5.3");
        assert_eq!(list[0].url, "https://htop.dev/");
        assert_eq!((&*list[1].name, &*list[1].arch), ("base", "any"));
    }

    #[test]
    fn reads_searches_and_owners() {
        let found = parse_search(
            "extra/gimp 3.2.8-2 (group) [installed]\n    Image editor\n\
             extra/gimp-help-ca 3.2.0-2\n    Help\n",
        );
        assert_eq!(found.len(), 2);
        assert_eq!(
            (&*found[0].name, &*found[0].summary),
            ("gimp", "Image editor")
        );
        let owners = parse_owners("/usr/share/applications/a b.desktop is owned by htop 3.5-1\n");
        assert_eq!(
            owners[&PathBuf::from("/usr/share/applications/a b.desktop")].0,
            "htop"
        );
    }
}
