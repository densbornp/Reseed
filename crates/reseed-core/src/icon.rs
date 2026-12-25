//! Finds the image file for an icon name from a `.desktop` file.

use std::path::{Path, PathBuf};

use crate::system;

/// Sizes in order of preference: sharp at list size, without loading huge files.
const SIZES: &[&str] = &[
    "scalable", "128x128", "96x96", "64x64", "256x256", "72x72", "48x48", "512x512", "32x32",
];

#[derive(Debug, Clone)]
pub struct IconFinder {
    /// Folders that contain `hicolor` and other icon themes.
    roots: Vec<PathBuf>,
}

impl IconFinder {
    pub fn system() -> Self {
        let mut roots: Vec<PathBuf> = system::data_home()
            .map(|d| d.join("icons"))
            .into_iter()
            .collect();
        roots.push("/usr/local/share/icons".into());
        roots.push("/usr/share/icons".into());
        Self { roots }
    }

    pub fn new(roots: Vec<PathBuf>) -> Self {
        Self { roots }
    }

    pub fn find(&self, icon: &str) -> Option<PathBuf> {
        if icon.is_empty() {
            return None;
        }
        if icon.starts_with('/') {
            return Some(PathBuf::from(icon)).filter(|p| p.is_file());
        }
        // Some entries wrongly include the extension.
        let name = icon
            .strip_suffix(".png")
            .or_else(|| icon.strip_suffix(".svg"))
            .unwrap_or(icon);
        if name.contains('/') {
            return None;
        }
        self.roots
            .iter()
            .find_map(|root| in_theme(root, name))
            .or_else(|| with_extension(Path::new("/usr/share/pixmaps"), name))
    }
}

fn in_theme(root: &Path, name: &str) -> Option<PathBuf> {
    let hicolor = SIZES
        .iter()
        .find_map(|size| with_extension(&root.join("hicolor").join(size).join("apps"), name));
    // Desktop environments keep the icons of their own apps in their default theme.
    hicolor.or_else(|| {
        ["breeze/apps/64", "breeze/apps/48", "Adwaita/scalable/apps"]
            .iter()
            .find_map(|dir| with_extension(&root.join(dir), name))
    })
}

fn with_extension(dir: &Path, name: &str) -> Option<PathBuf> {
    ["svg", "png"]
        .iter()
        .map(|ext| dir.join(format!("{name}.{ext}")))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_missing_and_relative_paths() {
        let finder = IconFinder::new(vec!["/nonexistent".into()]);
        assert_eq!(finder.find(""), None);
        assert_eq!(finder.find("/nonexistent/icon.png"), None);
        assert_eq!(finder.find("../../etc/passwd"), None);
    }
}
