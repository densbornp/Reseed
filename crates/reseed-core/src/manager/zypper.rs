//! openSUSE.

use std::collections::{HashMap, HashSet};

use super::{Found, Listed, cells, version, wildcard};
use crate::scan::{ScanError, output};

/// Never refreshes: that would need root rights.
const QUIET: [&str; 2] = ["--quiet", "--no-refresh"];

pub async fn list() -> Result<Vec<Listed>, ScanError> {
    let [quiet, no_refresh] = QUIET;
    let args = [quiet, no_refresh, "packages", "--userinstalled"];
    let (packages, details) = tokio::try_join!(
        output("zypper", &args, false),
        output(
            "rpm",
            &["-qa", "--qf", "%{NAME}\\t%{URL}\\t%{SUMMARY}\\n"],
            false
        ),
    )?;
    let details: Details = details
        .lines()
        .filter_map(|l| {
            let (name, rest) = l.split_once('\t')?;
            Some((name, rest.split_once('\t')?))
        })
        .collect();
    Ok(parse_list(&packages, &details))
}

/// Web page and summary by package name.
type Details<'a> = HashMap<&'a str, (&'a str, &'a str)>;

/// "i+ | Repository | Name | Version | Arch"
fn parse_list(text: &str, details: &Details) -> Vec<Listed> {
    // The same package can be listed once per repository and version.
    let mut seen = HashSet::new();
    text.lines()
        .filter_map(|l| {
            let &[status, repo, name, full, arch] = cells(l).as_slice() else {
                return None;
            };
            let (url, summary) = details.get(name).copied().unwrap_or_default();
            (status.starts_with('i') && seen.insert((name, arch))).then(|| Listed {
                name: name.into(),
                arch: arch.into(),
                version: version(full).into(),
                // "@System" is installed, but in no repository.
                repo: (!repo.starts_with('@')).then(|| repo.into()),
                summary: summary.into(),
                url: url.into(),
            })
        })
        .collect()
}

pub async fn repos() -> Result<HashSet<String>, ScanError> {
    let text = output("zypper", &["--quiet", "repos"], false).await?;
    Ok(parse_repos(&text))
}

/// "4 | Alias | Name | Yes | …"
fn parse_repos(text: &str) -> HashSet<String> {
    text.lines()
        .map(cells)
        .filter(|c| c.len() > 3 && c[3] == "Yes")
        .map(|c| c[2].to_string())
        .collect()
}

pub async fn offers(names: &[&str]) -> Result<Vec<Found>, ScanError> {
    let mut args = QUIET.to_vec();
    args.extend(["search", "--details", "--match-exact", "--type", "package"]);
    args.extend(names);
    // Fails if nothing was found.
    Ok(parse_offers(&output("zypper", &args, true).await?))
}

/// "i+ | Name | package | Version | Arch | Repository"
fn parse_offers(text: &str) -> Vec<Found> {
    text.lines()
        .filter_map(|l| {
            let &[_, name, "package", _, arch, repo] = cells(l).as_slice() else {
                return None;
            };
            // In no repository, only installed: "(System Packages)"
            (!repo.starts_with('(')).then(|| Found {
                name: name.into(),
                arch: arch.into(),
                summary: String::new(),
            })
        })
        .collect()
}

pub async fn search(words: &[String]) -> Result<Vec<Found>, ScanError> {
    let words = wildcard(words);
    let mut args = QUIET.to_vec();
    args.extend(["search", "--type", "package", &words]);
    Ok(parse_search(&output("zypper", &args, true).await?))
}

/// "  | Name | Summary | package"
fn parse_search(text: &str) -> Vec<Found> {
    text.lines()
        .filter_map(|l| {
            let cells = cells(l);
            // The summary can contain the separator too.
            let [_, name, summary @ .., "package"] = cells.as_slice() else {
                return None;
            };
            Some(Found {
                name: name.to_string(),
                arch: std::env::consts::ARCH.into(),
                summary: summary.join(" | "),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tables() {
        let list = parse_list(
            "\nS  | Repository | Name | Version | Arch\n---+------+-----+----+---\n\
             i+ | Oss        | bash | 5.3-1.1 | x86_64\n\
             i+ | Update     | bash | 5.3-1.1 | x86_64\n\
             i+ | @System    | mine | 1-1     | noarch\n",
            &[("bash", ("https://b.org", "Shell"))].into(),
        );
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].repo.as_deref(), Some("Oss"));
        assert_eq!(list[0].summary, "Shell");
        assert_eq!(list[0].url, "https://b.org");
        assert_eq!(list[1].repo, None);

        let repos = parse_repos(
            "# | Alias | Name | Enabled | GPG Check | Refresh\n--+--+--+--+--+--\n\
             1 | a | Debug | No | ---- | ----\n2 | b | Oss | Yes | (r ) Yes | Yes\n",
        );
        assert_eq!(repos, ["Oss".to_string()].into());

        let offers = parse_offers(
            "S | Name | Type | Version | Arch | Repository\n\
             i+ | htop | package | 3.5 | x86_64 | Oss\n\
             i+ | mine | package | 1 | noarch | (System Packages)\n",
        );
        assert_eq!(offers.len(), 1);

        let found =
            parse_search("  | gimp | Image | Program | package\nNo matching items found.\n");
        assert_eq!(found[0].summary, "Image | Program");
    }
}
