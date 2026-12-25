//! Fedora (dnf 5) and RHEL with its relatives (dnf 4).

use std::collections::{BTreeMap, HashSet};

use super::{Found, Listed, version, wildcard};
use crate::scan::{ScanError, output};

/// The two versions have different options for skipping unavailable packages.
pub fn is_version_4() -> bool {
    std::fs::canonicalize("/usr/bin/dnf").is_ok_and(|p| !p.ends_with("dnf5"))
}

pub async fn list() -> Result<Vec<Listed>, ScanError> {
    let format = "%{name}\\t%{evr}\\t%{arch}\\t%{from_repo}\\t%{url}\\t%{summary}\\n";
    let args = ["-q", "repoquery", "--userinstalled", "--qf", format];
    Ok(parse_list(&output("dnf", &args, false).await?))
}

fn parse_list(text: &str) -> Vec<Listed> {
    // Keyed by name and architecture: several kernels count as one package.
    let mut packages = BTreeMap::new();
    for line in text.lines() {
        let mut fields = line.splitn(6, '\t');
        let mut next = || fields.next().map(str::trim).unwrap_or_default();
        let (name, evr, arch) = (next(), next(), next());
        let (repo, url, summary) = (next(), next(), next());
        if name.is_empty() || arch.is_empty() {
            continue;
        }
        // Like "@commandline" or "<unknown>".
        let unknown = repo.is_empty() || repo.starts_with(['@', '<']);
        let package = Listed {
            name: name.into(),
            arch: arch.into(),
            version: version(evr).into(),
            repo: (!unknown).then(|| repo.into()),
            summary: summary.into(),
            url: url.into(),
        };
        packages.insert((name, arch), package);
    }
    packages.into_values().collect()
}

pub async fn repos() -> Result<HashSet<String>, ScanError> {
    let text = output("dnf", &["-q", "repolist", "--enabled"], false).await?;
    let names = text.lines().filter_map(|l| l.split_whitespace().next());
    Ok(names.map(str::to_string).collect())
}

pub async fn offers(names: &[&str]) -> Result<Vec<Found>, ScanError> {
    query(names).await
}

pub async fn search(words: &[String]) -> Result<Vec<Found>, ScanError> {
    query(&[&wildcard(words)]).await
}

async fn query(names: &[&str]) -> Result<Vec<Found>, ScanError> {
    let format = "%{name}\\t%{arch}\\t%{summary}\\n";
    let mut args = vec!["-q", "repoquery", "--available", "--qf", format];
    args.extend(names);
    let text = output("dnf", &args, false).await?;
    Ok(text
        .lines()
        .filter_map(|l| {
            let mut fields = l.splitn(3, '\t');
            Some(Found {
                name: fields.next()?.into(),
                arch: fields.next()?.into(),
                summary: fields.next()?.into(),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_package_list() {
        let list = parse_list(
            "firefox\t0:140.0-1.fc45\tx86_64\tupdates\thttps://a.org\tMozilla Firefox\n\
             \n\
             kernel\t7.3.9-300.fc45\tx86_64\tupdates\t\tThe Linux kernel\n\
             kernel\t7.3.10-300.fc45\tx86_64\tupdates\t\tThe Linux kernel\n\
             heroic\t2.1-1\tx86_64\t@commandline\t\tGames\n\
             bisq\t1.9-1\tx86_64\t<unknown>\t\t\n",
        );
        let by_name = |n: &str| list.iter().find(|p| p.name == n).unwrap();
        assert_eq!(list.len(), 4);
        assert_eq!(by_name("firefox").repo.as_deref(), Some("updates"));
        assert_eq!(by_name("firefox").url, "https://a.org");
        assert_eq!(by_name("firefox").summary, "Mozilla Firefox");
        assert_eq!(by_name("kernel").version, "7.3.10");
        assert_eq!(by_name("heroic").repo, None);
        assert_eq!(by_name("bisq").repo, None);
    }
}
