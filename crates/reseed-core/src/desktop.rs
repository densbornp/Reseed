//! Reads `.desktop` files, the entries of the application menu.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DesktopEntry {
    pub path: PathBuf,
    pub name: String,
    pub comment: String,
    pub icon: String,
    pub exec: String,
    pub try_exec: String,
    pub appimage_version: String,
    /// An application that is meant to be shown in the menu.
    pub visible: bool,
}

impl DesktopEntry {
    pub fn read(path: &Path) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        Some(Self::parse(path, &String::from_utf8_lossy(&bytes)))
    }

    pub fn parse(path: &Path, text: &str) -> Self {
        let mut entry = Self {
            path: path.to_path_buf(),
            ..Self::default()
        };
        let (mut is_app, mut hidden, mut in_main_group) = (false, false, false);
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                in_main_group = line == "[Desktop Entry]";
                continue;
            }
            let Some((key, value)) = line.split_once('=').filter(|_| in_main_group) else {
                continue;
            };
            let value = value.trim();
            match key.trim_end() {
                "Type" => is_app = value == "Application",
                "NoDisplay" | "Hidden" => hidden |= value == "true",
                "Name" => entry.name = value.into(),
                "Comment" => entry.comment = value.into(),
                "Icon" => entry.icon = value.into(),
                "Exec" => entry.exec = value.into(),
                "TryExec" => entry.try_exec = value.into(),
                "X-AppImage-Version" => entry.appimage_version = value.into(),
                _ => {}
            }
        }
        entry.visible = is_app && !hidden && !entry.name.is_empty();
        entry
    }

    /// Absolute paths mentioned in the command, such as the AppImage it starts.
    pub fn exec_paths(&self) -> Vec<PathBuf> {
        let mut paths: Vec<_> = split_command(&self.exec)
            .into_iter()
            .chain([self.try_exec.clone()])
            .filter(|w| w.starts_with('/'))
            .map(PathBuf::from)
            .collect();
        paths.dedup();
        paths
    }
}

/// All entries directly inside `dir`, sorted by path. Empty if it can't be read.
pub fn read_dir(dir: &Path) -> Vec<DesktopEntry> {
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
        .collect();
    paths.sort();
    paths.iter().filter_map(|p| DesktopEntry::read(p)).collect()
}

/// Splits an `Exec` value into words, honouring double quotes and backslashes.
pub(crate) fn split_command(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            '\\' => word.extend(chars.next()),
            c if c.is_whitespace() && !quoted => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_main_group_only() {
        let e = DesktopEntry::parse(
            Path::new("/a.desktop"),
            "[Desktop Entry]\nType=Application\nName=Anytype\nName[de]=Anders\nIcon=any\n\
             X-AppImage-Version=0.45.3\n[Desktop Action new]\nName=New window\nNoDisplay=true\n",
        );
        assert_eq!(e.name, "Anytype");
        assert_eq!(e.icon, "any");
        assert_eq!(e.appimage_version, "0.45.3");
        assert!(e.visible);
    }

    #[test]
    fn hidden_entries_and_links_are_not_visible() {
        let visible = |s: &str| {
            DesktopEntry::parse(Path::new("/a"), &format!("[Desktop Entry]\nName=A\n{s}")).visible
        };
        assert!(visible("Type=Application\nNoDisplay=false"));
        assert!(!visible("Type=Application\nNoDisplay=true"));
        assert!(!visible("Type=Link"));
    }

    #[test]
    fn finds_paths_in_commands() {
        let e = DesktopEntry {
            exec: r#"env A=1 "/home/me/My Apps/x.AppImage" --flag %U"#.into(),
            ..Default::default()
        };
        assert_eq!(
            e.exec_paths(),
            [PathBuf::from("/home/me/My Apps/x.AppImage")]
        );
    }
}
