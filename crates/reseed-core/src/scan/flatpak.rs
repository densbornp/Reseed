//! Flatpak apps, without the runtimes they depend on.

use std::path::PathBuf;

use super::{ScanError, blocking, output};
use crate::icon::IconFinder;
use crate::model::{Origin, Program};
use crate::system;

pub async fn scan() -> Result<Vec<Program>, ScanError> {
    let list = output(
        "flatpak",
        &[
            "list",
            "--app",
            "--columns=application,name,version,branch,arch,origin,installation,description",
        ],
        false,
    )
    .await?;
    blocking(move || parse(&list, &icon_finder())).await
}

fn icon_finder() -> IconFinder {
    let mut roots: Vec<PathBuf> = system::data_home()
        .map(|d| d.join("flatpak/exports/share/icons"))
        .into_iter()
        .collect();
    roots.push("/var/lib/flatpak/exports/share/icons".into());
    IconFinder::new(roots)
}

fn parse(list: &str, icons: &IconFinder) -> Vec<Program> {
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
                origin: Origin::Flatpak {
                    app_id: app_id.to_string(),
                    branch: branch.to_string(),
                    arch: arch.to_string(),
                    remote: remote.to_string(),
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
        let list = parse(
            "org.gimp.GIMP\tGIMP\t3.0\tstable\tx86_64\tflathub\tuser\tEdit images\n\
             com.example.App\t\t\tmaster\tx86_64\texample-origin\tsystem\t\n",
            &IconFinder::new(vec![]),
        );
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "GIMP");
        assert_eq!(list[0].summary, "Edit images");
        assert_eq!(list[1].name, "com.example.App");
        assert!(matches!(
            &list[1].origin,
            Origin::Flatpak { remote, installation, .. }
                if remote == "example-origin" && installation == "system"
        ));
    }

    #[test]
    fn empty_output_is_an_empty_list() {
        assert!(parse("", &IconFinder::new(vec![])).is_empty());
    }
}
