//! Flatpak apps, without the runtimes they depend on.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::{ScanError, blocking, output};
use crate::icon::IconFinder;
use crate::model::{Origin, Program};
use crate::project;
use crate::system;

pub async fn scan() -> Result<Vec<Program>, ScanError> {
    let (list, remotes) = tokio::join!(
        output(
            "flatpak",
            &[
                "list",
                "--app",
                "--columns=application,name,version,branch,arch,origin,installation,description",
            ],
            false,
        ),
        output(
            "flatpak",
            &["remotes", "--show-disabled", "--columns=name,url,options",],
            false,
        ),
    );
    let (list, remotes) = (list?, parse_remotes(&remotes?));
    blocking(move || {
        let mut programs = parse(&list, &remotes, &icon_finder());
        for program in &mut programs {
            program.homepage = homepage(&program.origin);
        }
        programs
    })
    .await
}

/// From the description that comes with the app.
fn homepage(origin: &Origin) -> Option<String> {
    let Origin::Flatpak {
        app_id,
        branch,
        arch,
        installation,
        ..
    } = origin
    else {
        return None;
    };
    let root = match installation.as_str() {
        "user" => system::data_home()?.join("flatpak"),
        "system" => "/var/lib/flatpak".into(),
        // Can be anywhere.
        _ => return None,
    };
    let share: PathBuf = [
        root.as_path(),
        Path::new("app"),
        Path::new(app_id),
        Path::new(arch),
        Path::new(branch),
        Path::new("active/files/share"),
    ]
    .iter()
    .collect();
    let folders = ["metainfo", "appdata", "app-info/xmls"].map(|f| share.join(f));
    let components = project::read_folders(&folders);
    let urls = project::choose(&components, &format!("{app_id}.desktop"))?;
    project::best(urls, "")
}

/// (remote, installation) → URL
type Remotes = HashMap<(String, String), String>;

/// Apps installed from a downloaded file get a remote without URL, which is left out.
fn parse_remotes(text: &str) -> Remotes {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split('\t').map(str::trim);
            let (name, url, options) = (fields.next()?, fields.next()?, fields.next()?);
            // The first option is the installation: "system,oci".
            let installation = options.split(',').next()?;
            (!url.is_empty() && url != "-")
                .then(|| ((name.into(), installation.into()), url.into()))
        })
        .collect()
}

fn icon_finder() -> IconFinder {
    let mut roots: Vec<PathBuf> = system::data_home()
        .map(|d| d.join("flatpak/exports/share/icons"))
        .into_iter()
        .collect();
    roots.push("/var/lib/flatpak/exports/share/icons".into());
    IconFinder::new(roots)
}

fn parse(list: &str, remotes: &Remotes, icons: &IconFinder) -> Vec<Program> {
    list.lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.splitn(8, '\t').map(str::trim).collect();
            let &[
                app_id,
                name,
                version,
                branch,
                arch,
                remote,
                installation,
                ref rest @ ..,
            ] = fields.as_slice()
            else {
                return None;
            };
            Some(Program {
                name: if name.is_empty() { app_id } else { name }.to_string(),
                summary: rest.first().copied().unwrap_or_default().to_string(),
                version: version.to_string(),
                is_app: true,
                icon: icons.find(app_id),
                homepage: None,
                origin: Origin::Flatpak {
                    app_id: app_id.to_string(),
                    branch: branch.to_string(),
                    arch: arch.to_string(),
                    remote: remote.to_string(),
                    remote_url: remotes
                        .get(&(remote.to_string(), installation.to_string()))
                        .cloned(),
                    installation: installation.to_string(),
                },
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_list() {
        let remotes = parse_remotes(
            "flathub\thttps://dl.flathub.org/repo/\tuser\n\
             example-origin\t\tsystem,disabled,no-enumerate\n",
        );
        let list = parse(
            "org.gimp.GIMP\tGIMP\t3.0\tstable\tx86_64\tflathub\tuser\tEdit images\n\
             com.example.App\t\t\tmaster\tx86_64\texample-origin\tsystem\t\n",
            &remotes,
            &IconFinder::new(vec![]),
        );
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "GIMP");
        assert_eq!(list[0].summary, "Edit images");
        assert!(list[0].has_source());
        assert!(!list[1].has_source());
        assert_eq!(list[1].name, "com.example.App");
        assert!(matches!(
            &list[1].origin,
            Origin::Flatpak { remote, installation, .. }
                if remote == "example-origin" && installation == "system"
        ));
    }

    #[test]
    fn empty_output_is_an_empty_list() {
        assert!(parse("", &Remotes::new(), &IconFinder::new(vec![])).is_empty());
    }
}
