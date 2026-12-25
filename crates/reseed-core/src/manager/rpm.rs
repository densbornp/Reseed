//! What dnf and zypper have in common: the RPM database.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use super::Owner;
use crate::scan::{ScanError, output};

pub async fn installed() -> Result<HashSet<String>, ScanError> {
    let list = output("rpm", &["-qa", "--qf", "%{NAME}.%{ARCH}\\n"], false).await?;
    Ok(list.lines().map(str::to_string).collect())
}

pub async fn owners(files: &[&str]) -> Result<HashMap<PathBuf, Owner>, ScanError> {
    // Prints every file of each package, so the lines for our files are exact even if
    // two packages own the same one.
    let mut args = vec!["-qf", "--qf", "[%{=NAME}\\t%{=ARCH}\\t%{FILENAMES}\\n]"];
    args.extend(files);
    // rpm reports an error if any file belongs to no package, which is normal here.
    Ok(parse_owners(&output("rpm", &args, true).await?, files))
}

fn parse_owners(text: &str, files: &[&str]) -> HashMap<PathBuf, Owner> {
    let files: HashSet<&str> = files.iter().copied().collect();
    text.lines()
        .filter_map(|l| {
            let mut fields = l.splitn(3, '\t');
            let (name, arch, file) = (fields.next()?, fields.next()?, fields.next()?);
            files
                .contains(file)
                .then(|| (file.into(), (name.into(), Some(arch.into()))))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_files_in_question() {
        let owners = parse_owners(
            "firefox\tx86_64\t/usr/bin/firefox\nfirefox\tx86_64\t/a.desktop\n\
             file /b.desktop is not owned by any package\n",
            &["/a.desktop", "/b.desktop"],
        );
        assert_eq!(owners.len(), 1);
        assert_eq!(
            owners[&PathBuf::from("/a.desktop")],
            ("firefox".into(), Some("x86_64".into()))
        );
    }
}
