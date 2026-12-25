//! AppImages. There is no list of them anywhere, so this looks in the usual folders
//! and at every AppImage that a menu entry starts. The files are never executed.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::desktop::{DesktopEntry, read_dir};
use crate::icon::IconFinder;
use crate::model::{Origin, Program};
use crate::system;
use crate::{menu as content, project};

/// The usual folders, below the home folder.
pub const FOLDERS: [&str; 6] = [
    "AppImages",
    "Applications",
    ".local/bin",
    "bin",
    "Desktop",
    "Downloads",
];

pub fn scan(extra: Vec<PathBuf>) -> Vec<Program> {
    let home = system::home();
    let folders = home
        .iter()
        .flat_map(|h| FOLDERS.map(|d| h.join(d)))
        .chain(["/opt".into()])
        .chain(extra);
    let menu = system::data_home()
        .map(|d| read_dir(&d.join("applications")))
        .unwrap_or_default();
    scan_in(folders, &menu, &IconFinder::system())
}

fn scan_in(
    folders: impl Iterator<Item = PathBuf>,
    menu: &[DesktopEntry],
    icons: &IconFinder,
) -> Vec<Program> {
    // Resolved paths, so links and overlapping folders don't cause duplicates.
    let menu: Vec<(&DesktopEntry, Vec<PathBuf>)> = menu
        .iter()
        .map(|e| {
            let paths = e.exec_paths();
            (
                e,
                paths.iter().filter_map(|p| p.canonicalize().ok()).collect(),
            )
        })
        .collect();
    let in_folders = folders
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .flatten()
        .filter_map(|e| e.path().canonicalize().ok());
    let candidates: BTreeSet<PathBuf> = in_folders
        .chain(menu.iter().flat_map(|(_, paths)| paths.iter().cloned()))
        .collect();

    candidates
        .into_iter()
        .filter_map(|path| {
            let (size, update_info) = inspect(&path)?;
            let entry = menu
                .iter()
                .find(|(_, paths)| paths.contains(&path))
                .map(|(e, _)| *e);
            let (file_name, file_version) = from_file_name(&path);
            Some(Program {
                name: entry
                    .map(|e| e.name.clone())
                    .filter(|n| !n.is_empty())
                    .unwrap_or(file_name),
                summary: entry.map(|e| e.comment.clone()).unwrap_or_default(),
                version: entry
                    .map(|e| e.appimage_version.clone())
                    .filter(|v| !v.is_empty())
                    .unwrap_or(file_version),
                is_app: true,
                icon: entry.and_then(|e| icons.find(&e.icon)),
                homepage: project::best(
                    &content::urls(&path),
                    &update_info
                        .as_deref()
                        .and_then(project::from_update_info)
                        .unwrap_or_default(),
                ),
                origin: Origin::AppImage {
                    path,
                    size,
                    update_info,
                },
            })
        })
        .collect()
}

/// Size and update information, or `None` if the file is not an AppImage.
fn inspect(path: &Path) -> Option<(u64, Option<String>)> {
    // Checked before opening: opening a named pipe would block.
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    let mut file = File::open(path).ok()?;
    let mut header = [0; 64];
    file.read_exact(&mut header).ok()?;
    is_appimage(&header).then(|| (meta.len(), update_info(&mut file, &header)))
}

pub(crate) fn is_appimage(header: &[u8; 64]) -> bool {
    header.starts_with(b"\x7fELF") && matches!(&header[8..11], b"AI\x01" | b"AI\x02")
}

/// The table of sections in an ELF file.
struct Sections {
    offset: u64,
    entry_size: u64,
    count: u64,
    /// Index of the section with the names of all others.
    names: u64,
}

/// A little-endian number.
fn num(bytes: &[u8], at: usize, len: usize) -> Option<u64> {
    let bytes = bytes.get(at..at + len)?;
    Some(bytes.iter().rev().fold(0, |n, b| n << 8 | u64::from(*b)))
}

fn sections(header: &[u8; 64]) -> Option<Sections> {
    if header[5] != 1 {
        return None; // Big-endian: no AppImages exist for such machines.
    }
    let (table, sizes) = if header[4] == 2 {
        (num(header, 40, 8)?, 58)
    } else {
        (num(header, 32, 4)?, 46)
    };
    Some(Sections {
        offset: table,
        entry_size: num(header, sizes, 2)?,
        count: num(header, sizes + 2, 2)?,
        names: num(header, sizes + 4, 2)?,
    })
}

/// Where the program that starts the AppImage ends and its file system begins.
pub(crate) fn content_offset(header: &[u8; 64]) -> Option<u64> {
    let s = sections(header)?;
    s.offset.checked_add(s.entry_size * s.count)
}

/// Reads the ELF section `.upd_info`, where AppImages store their update source.
fn update_info(file: &mut (impl Read + Seek), header: &[u8; 64]) -> Option<String> {
    const MAX: u64 = 64 * 1024;
    let is_64 = header[4] == 2;
    let Sections {
        offset: table,
        entry_size,
        count,
        names: names_index,
    } = sections(header)?;
    let mut read_at = |offset: u64, len: u64| {
        let mut buf = vec![0; usize::try_from(len.min(MAX)).ok()?];
        file.seek(SeekFrom::Start(offset)).ok()?;
        file.read_exact(&mut buf).ok()?;
        Some(buf)
    };
    let sections = read_at(table, entry_size * count)?;
    let section = |i: u64| {
        let start = usize::try_from(i * entry_size).ok()?;
        let s = sections.get(start..start + usize::try_from(entry_size).ok()?)?;
        let (offset, size) = if is_64 {
            (num(s, 24, 8)?, num(s, 32, 8)?)
        } else {
            (num(s, 16, 4)?, num(s, 20, 4)?)
        };
        Some((num(s, 0, 4)?, offset, size))
    };
    let (_, names_offset, names_size) = section(names_index)?;
    let names = read_at(names_offset, names_size)?;
    let (_, offset, size) = (0..count).filter_map(section).find(|(name, ..)| {
        usize::try_from(*name)
            .ok()
            .and_then(|n| names.get(n..))
            .is_some_and(|n| n.starts_with(b".upd_info\0"))
    })?;
    let data = read_at(offset, size)?;
    let text = data.split(|b| *b == 0).next().unwrap_or_default();
    let text = String::from_utf8_lossy(text).trim().to_string();
    Some(text).filter(|t| !t.is_empty())
}

/// Guesses name and version: "FreeTube-0.23.1-x86_64.AppImage" → ("FreeTube", "0.23.1").
fn from_file_name(path: &Path) -> (String, String) {
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    let stem = match file.rsplit_once('.') {
        Some((stem, ext)) if ext.eq_ignore_ascii_case("appimage") => stem,
        _ => &file,
    };
    let is_version = |w: &str| {
        let w = w.strip_prefix('v').unwrap_or(w);
        w.starts_with(|c: char| c.is_ascii_digit()) && w.contains('.')
    };
    let is_platform = |w: &str| {
        ["x86", "64", "x64", "amd64", "aarch64", "arm64", "linux"]
            .contains(&w.to_lowercase().as_str())
    };
    let words: Vec<&str> = stem
        .split(['-', '_', ' '])
        .filter(|w| !w.is_empty())
        .collect();
    let name: Vec<&str> = words
        .iter()
        .copied()
        .take_while(|w| !is_version(w) && !is_platform(w))
        .collect();
    let version = words.iter().copied().find(|w| is_version(w));
    (
        if name.is_empty() {
            stem.to_string()
        } else {
            name.join(" ")
        },
        version
            .map(|v| v.strip_prefix('v').unwrap_or(v).to_string())
            .unwrap_or_default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal 64-bit AppImage: header, update info, section names, section table.
    fn appimage(info: &str) -> Vec<u8> {
        let names = b"\0.upd_info\0";
        let (info_at, names_at) = (64, 64 + info.len());
        let table_at = names_at + names.len();
        let mut f = vec![0u8; 64];
        f[..11].copy_from_slice(b"\x7fELF\x02\x01\x01\0AI\x02");
        f[40..48].copy_from_slice(&(table_at as u64).to_le_bytes());
        f[58] = 64;
        f[60] = 2;
        f[62] = 1;
        f.extend(info.as_bytes());
        f.extend(names);
        for (name, offset, size) in [(1u32, info_at, info.len()), (0, names_at, names.len())] {
            let mut s = [0u8; 64];
            s[..4].copy_from_slice(&name.to_le_bytes());
            s[24..32].copy_from_slice(&(offset as u64).to_le_bytes());
            s[32..40].copy_from_slice(&(size as u64).to_le_bytes());
            f.extend(s);
        }
        f
    }

    #[test]
    fn reads_update_information() {
        let read = |bytes: Vec<u8>| {
            let header: [u8; 64] = bytes[..64].try_into().unwrap();
            assert!(is_appimage(&header));
            update_info(&mut std::io::Cursor::new(bytes), &header)
        };
        assert_eq!(
            read(appimage("zsync|https://example.org/a.zsync\0\0")).as_deref(),
            Some("zsync|https://example.org/a.zsync")
        );
        assert_eq!(read(appimage("\0\0\0\0")), None);

        // Damaged files must not cause a panic.
        let mut broken = appimage("zsync|x");
        broken[40..64].fill(0xff);
        assert_eq!(read(broken), None);
        let mut short = appimage("zsync|x");
        short.truncate(100);
        assert_eq!(read(short), None);
    }

    #[test]
    fn finds_appimages_once_and_uses_the_menu_entry() {
        let dir = std::env::temp_dir().join(format!("reseed-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let app = dir.join("some_app");
        std::fs::write(&app, appimage("")).unwrap();
        std::fs::write(dir.join("Other-1.2.AppImage"), appimage("")).unwrap();
        std::fs::write(dir.join("fake.AppImage"), "not an AppImage").unwrap();
        let entry = DesktopEntry {
            name: "Some App".into(),
            exec: format!("\"{}\" %U", app.display()),
            ..Default::default()
        };
        let found = scan_in(
            [dir.clone(), dir.clone()].into_iter(),
            &[entry],
            &IconFinder::new(vec![]),
        );
        std::fs::remove_dir_all(&dir).unwrap();

        let mut names: Vec<_> = found.iter().map(|p| p.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["Other", "Some App"]);
    }

    #[test]
    fn guesses_from_file_names() {
        let guess = |s: &str| from_file_name(Path::new(s));
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            guess("/a/FreeTube-0.23.1_temp_build.AppImage"),
            pair("FreeTube", "0.23.1")
        );
        assert_eq!(guess("nvim-linux-x86_64.appimage"), pair("nvim", ""));
        assert_eq!(guess("My_App-v2.0-x86_64.AppImage"), pair("My App", "2.0"));
        assert_eq!(guess("7.1.AppImage"), pair("7.1", "7.1"));
    }
}
