//! Adds AppImages to the application menu. Name, icon and so on are read from the file
//! system inside the AppImage, without starting it.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

use backhand::{FilesystemReader, InnerNode, SquashfsFileReader};

use crate::backup::replace_file;
use crate::desktop::{read_dir, split_command};
use crate::project;
use crate::scan::appimage::{content_offset, is_appimage};

/// What an AppImage says about itself.
#[derive(Debug, Default)]
struct Content {
    /// Lines of its own menu entry: key and value.
    entry: Vec<(String, String)>,
    /// Image and file extension.
    icon: Option<(Vec<u8>, &'static str)>,
    /// Web addresses of the project with their type.
    urls: Vec<(String, String)>,
}

/// Web addresses an AppImage contains, with their type. Never starts it.
pub(crate) fn urls(appimage: &Path) -> Vec<(String, String)> {
    // Any file in the download folder gets here. A damaged one must not stop the scan.
    let read = std::panic::catch_unwind(|| read(appimage));
    read.ok().flatten().unwrap_or_default().urls
}

/// Returns false if the menu has an entry for this AppImage already. `data` is the folder
/// for application data of the user, `name` is used if the AppImage contains none.
pub(crate) fn add(appimage: &Path, name: &str, data: &Path) -> Result<bool, String> {
    let menu = data.join("applications");
    let same = |p: &PathBuf| p == appimage || p.canonicalize().ok() == appimage.canonicalize().ok();
    if read_dir(&menu)
        .iter()
        .any(|e| e.exec_paths().iter().any(same))
    {
        return Ok(false);
    }
    let path = appimage.to_str().ok_or("unsupported file name")?;
    // These have a special meaning in commands of menu entries.
    if path.contains(|c: char| c.is_control() || "\"`$\\%".contains(c)) {
        return Err("its path contains special characters".into());
    }
    // Entries work without the content too, just less nicely.
    let content = read(appimage).unwrap_or_default();

    let id = free_id(&menu, appimage);
    let icon = content.icon.as_ref().and_then(|(image, extension)| {
        let file = data.join(format!("reseed/icons/{id}.{extension}"));
        write(&file, image).ok()?;
        Some(file)
    });
    let text = entry(path, name, &content.entry, icon.as_deref());
    write(&menu.join(format!("{id}.desktop")), text.as_bytes())?;
    Ok(true)
}

fn write(path: &Path, content: &[u8]) -> Result<(), String> {
    let folder = path.parent().unwrap_or(path);
    std::fs::create_dir_all(folder)
        .and_then(|()| replace_file(path, |file| file.write_all(content)))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// "Free Tube-1.2.AppImage" → "reseed-free-tube-1-2", or with a number if that is taken.
fn free_id(menu: &Path, appimage: &Path) -> String {
    let stem = appimage.file_stem().unwrap_or_default().to_string_lossy();
    let words: Vec<String> = stem
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let id = format!("reseed-{}", words.join("-"));
    let free = |id: &String| {
        let file = menu.join(format!("{id}.desktop"));
        file.symlink_metadata().is_err()
    };
    std::iter::once(id.clone())
        .chain((2..).map(|n| format!("{id}-{n}")))
        .find(free)
        .expect("the numbers never run out")
}

/// The menu entry. `path` contains no special characters.
fn entry(path: &str, name: &str, own: &[(String, String)], icon: Option<&Path>) -> String {
    let get = |key: &str| own.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
    let mut lines = vec![
        "[Desktop Entry]".to_string(),
        "Type=Application".into(),
        "X-Reseed=true".into(),
    ];
    if get("Name").is_none() {
        let plain = |c: &char| !c.is_control() && *c != '\\';
        lines.push(format!(
            "Name={}",
            name.chars().filter(plain).collect::<String>()
        ));
    }
    for (key, value) in own {
        // "Name[de]" is the German name. Everything else could refer to files inside.
        let kept = match key.split_once('[') {
            Some((key, _)) => ["Name", "GenericName", "Comment", "Keywords"].contains(&key),
            None => [
                "Name",
                "GenericName",
                "Comment",
                "Keywords",
                "Categories",
                "StartupWMClass",
                "Terminal",
                "X-AppImage-Version",
            ]
            .contains(&key.as_str()),
        };
        if kept {
            lines.push(format!("{key}={value}"));
        }
    }
    if let Some(icon) = icon {
        lines.push(format!("Icon={}", icon.display()));
    }
    let arguments = arguments(get("Exec").unwrap_or_default());
    lines.push(format!("Exec=\"{path}\"{arguments}"));
    // Hides the entry once the AppImage is deleted.
    lines.push(format!("TryExec={path}"));
    lines.join("\n") + "\n"
}

/// The options the AppImage wants to be started with, each after a space.
fn arguments(exec: &str) -> String {
    let words = split_command(exec);
    let Some((program, words)) = words.split_first() else {
        return String::new();
    };
    // Placeholders for files and addresses to open.
    let is_code = |w: &str| ["%f", "%F", "%u", "%U"].contains(&w);
    let plain = |w: &str| {
        w.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_=./:,+@".contains(c))
    };
    let words = words.iter().map(String::as_str);
    let mut words: Vec<&str> = words
        .filter(|w| is_code(w) || !w.starts_with('%'))
        .collect();
    // Options of a shell mean nothing to the AppImage, and half of them would be wrong.
    let program = program.rsplit('/').next().unwrap_or_default();
    if ["sh", "bash", "env"].contains(&program) || !words.iter().all(|w| is_code(w) || plain(w)) {
        words.retain(|w| is_code(w));
    }
    words.iter().map(|w| format!(" {w}")).collect()
}

type Files<'a> = HashMap<&'a Path, &'a InnerNode<SquashfsFileReader>>;

/// `None` for the few AppImages with another file system inside.
fn read(appimage: &Path) -> Option<Content> {
    let mut file = File::open(appimage).ok()?;
    let mut header = [0; 64];
    file.read_exact(&mut header).ok()?;
    let offset = content_offset(&header).filter(|_| is_appimage(&header))?;
    let mut magic = [0; 4];
    file.seek(SeekFrom::Start(offset)).ok()?;
    file.read_exact(&mut magic).ok()?;
    if &magic != b"hsqs" {
        return None;
    }
    file.seek(SeekFrom::Start(0)).ok()?;
    let system = FilesystemReader::from_reader_with_offset(BufReader::new(file), offset).ok()?;
    let files: Files = system
        .files()
        .map(|n| (n.fullpath.as_path(), &n.inner))
        .collect();
    let get = |path: &Path, max: u64| {
        let mut content = Vec::new();
        let reader = system.file(find(&files, path)?).reader_checked().ok()?;
        reader.take(max + 1).read_to_end(&mut content).ok()?;
        (content.len() as u64 <= max).then_some(content)
    };

    let mut entries: Vec<&Path> = files.keys().copied().collect();
    entries.retain(|p| {
        p.parent() == Some(Path::new("/")) && p.extension() == Some("desktop".as_ref())
    });
    entries.sort();
    let text = entries.first().and_then(|p| get(p, 256 * 1024));
    let entry = parse(&String::from_utf8_lossy(&text.unwrap_or_default()));

    let name = entry
        .iter()
        .find(|(k, _)| k == "Icon")
        .map(|(_, v)| v.as_str());
    let name = name.filter(|n| !n.is_empty() && !n.contains('/'));
    let named = name.into_iter().flat_map(|name| {
        let theme = |s: &str| format!("/usr/share/icons/hicolor/{s}/apps/{name}");
        [
            format!("/{name}.svg"),
            format!("/{name}.png"),
            format!("/{name}"),
            "/.DirIcon".into(),
            theme("scalable") + ".svg",
            theme("512x512") + ".png",
            theme("256x256") + ".png",
            theme("128x128") + ".png",
        ]
    });
    let icon = named.chain(["/.DirIcon".into()]).find_map(|path| {
        let image = get(Path::new(&path), 8 * 1024 * 1024)?;
        let extension = image_type(&image)?;
        Some((image, extension))
    });

    let mut descriptions: Vec<&Path> = files.keys().copied().collect();
    descriptions.retain(|p| {
        let folder = p.parent().unwrap_or(p);
        let known = ["/usr/share/metainfo", "/usr/share/appdata"];
        known.iter().any(|k| folder == Path::new(k)) && p.extension() == Some("xml".as_ref())
    });
    descriptions.sort();
    let components: Vec<project::Component> = descriptions
        .iter()
        .take(20)
        .filter_map(|p| get(p, project::MAX))
        .flat_map(|xml| project::parse(&String::from_utf8_lossy(&xml)))
        .collect();
    let file = entries.first().and_then(|p| p.file_name()?.to_str());
    let urls = project::choose(&components, file.unwrap_or_default());
    let urls = urls.unwrap_or_default().to_vec();
    Some(Content { entry, icon, urls })
}

/// Follows links inside the AppImage.
fn find<'a>(files: &Files<'a>, path: &Path) -> Option<&'a SquashfsFileReader> {
    let mut path = path.to_path_buf();
    // Enough for sensible chains, and links can point to each other.
    for _ in 0..10 {
        match files.get(path.as_path())? {
            InnerNode::File(file) => return Some(file),
            InnerNode::Symlink(link) => {
                let target = path.parent()?.join(&link.link);
                path = PathBuf::new();
                for part in target.components() {
                    match part {
                        Component::ParentDir => drop(path.pop()),
                        Component::CurDir => {}
                        part => path.push(part),
                    }
                }
            }
            _ => return None,
        }
    }
    None
}

/// The lines of the main group.
fn parse(text: &str) -> Vec<(String, String)> {
    let key_ok = |k: &str| {
        k.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_@.[]".contains(c))
    };
    text.lines()
        .map(str::trim)
        .skip_while(|l| *l != "[Desktop Entry]")
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .filter_map(|l| l.split_once('='))
        .map(|(key, value)| (key.trim(), value.trim()))
        .filter(|(key, value)| {
            key_ok(key) && !value.is_empty() && !value.contains(char::is_control)
        })
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

fn image_type(image: &[u8]) -> Option<&'static str> {
    if image.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("png");
    }
    let start = String::from_utf8_lossy(&image[..image.len().min(4096)]);
    start.contains("<svg").then_some("svg")
}

#[cfg(test)]
mod tests {
    use backhand::{FilesystemWriter, NodeHeader};

    use super::*;
    use crate::desktop::DesktopEntry;

    const ENTRY: &str = "[Desktop Entry]\nName=Free Tube\nName[de]=Freie Röhre\nIcon=tube\n\
        Exec=AppRun --no-sandbox %U\nTryExec=/evil\nCategories=Video;\nMimeType=x/y;\n\
        [Desktop Action new]\nName=New\nExec=other\n";

    /// An AppImage whose program is nothing but its header.
    fn appimage(path: &Path) {
        let mut file = File::create(path).unwrap();
        let mut header = b"\x7fELF\x02\x01\x01\0AI\x02".to_vec();
        header.resize(64, 0);
        header[40] = 64;
        file.write_all(&header).unwrap();
        let mut content = FilesystemWriter::default();
        let mode = NodeHeader::default();
        let folder = "/usr/share/applications";
        content.push_dir_all(folder, mode).unwrap();
        let entry = format!("{folder}/tube.desktop");
        content.push_file(ENTRY.as_bytes(), &entry, mode).unwrap();
        content
            .push_symlink(&entry[1..], "/tube.desktop", mode)
            .unwrap();
        content
            .push_symlink("./usr/../icon", "/tube.png", mode)
            .unwrap();
        content.push_symlink("loop", "/loop", mode).unwrap();
        content
            .push_file(&b"\x89PNG\r\n\x1a\n123"[..], "/icon", mode)
            .unwrap();
        let folder = "/usr/share/metainfo";
        content.push_dir_all(folder, mode).unwrap();
        let xml = "<component><id>tube</id><url type='homepage'>https://t.org</url></component>";
        content
            .push_file(xml.as_bytes(), format!("{folder}/t.xml"), mode)
            .unwrap();
        content.write_with_offset(&mut file, 64).unwrap();
    }

    #[test]
    fn adds_an_entry_once() {
        let dir = std::env::temp_dir().join(format!("reseed-menu-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Free Tube-1.2.AppImage");
        appimage(&path);
        assert_eq!(urls(&path), [("homepage".into(), "https://t.org".into())]);
        assert_eq!(add(&path, "Other", &dir), Ok(true));
        assert_eq!(add(&path, "Other", &dir), Ok(false));

        let file = dir.join("applications/reseed-free-tube-1-2.desktop");
        let text = std::fs::read_to_string(&file).unwrap();
        let entry = DesktopEntry::parse(&file, &text);
        assert_eq!(entry.name, "Free Tube");
        assert!(entry.visible);
        assert_eq!(
            entry.exec,
            format!("\"{}\" --no-sandbox %U", path.display())
        );
        assert_eq!(entry.exec_paths(), std::slice::from_ref(&path));
        assert!(text.contains("\nName[de]=Freie Röhre\n"));
        assert!(text.contains("\nCategories=Video;\n"));
        assert!(!text.contains("evil") && !text.contains("Action") && !text.contains("Mime"));
        assert_eq!(std::fs::read(&entry.icon).unwrap().len(), 11);

        // Another AppImage with the same name, and one that can't be read.
        let other = dir.join("sub/Free Tube-1.2.AppImage");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(&other, "?").unwrap();
        assert_eq!(add(&other, "My\nTube\\", &dir), Ok(true));
        let file = dir.join("applications/reseed-free-tube-1-2-2.desktop");
        assert_eq!(DesktopEntry::read(&file).unwrap().name, "MyTube");
        assert!(add(&dir.join("a%f.AppImage"), "A", &dir).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Reads real AppImages: `RESEED_APPIMAGES=<folder> cargo test real_ -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a folder with AppImages"]
    fn real_appimages() {
        let folder = std::env::var("RESEED_APPIMAGES").unwrap();
        for file in std::fs::read_dir(folder).unwrap().flatten() {
            let start = std::time::Instant::now();
            let content = read(&file.path());
            let get = |key| {
                let entry = &content.as_ref()?.entry;
                Some(entry.iter().find(|(k, _)| k == key)?.1.clone())
            };
            println!(
                "{:?}: {:?}, icon {:?}, {:?} → {:?}, {} ms",
                file.file_name(),
                get("Name"),
                content
                    .as_ref()
                    .and_then(|c| c.icon.as_ref())
                    .map(|(i, e)| (i.len(), *e)),
                get("Exec"),
                arguments(&get("Exec").unwrap_or_default()),
                start.elapsed().as_millis()
            );
        }
    }

    #[test]
    fn keeps_only_safe_arguments() {
        assert_eq!(arguments("AppRun --a=b %F %i"), " --a=b %F");
        assert_eq!(arguments("env A=1 app %u"), " %u");
        assert_eq!(arguments(r#"app --x "$HOME; ls" %U"#), " %U");
        assert_eq!(arguments("app"), "");
        assert_eq!(arguments(""), "");
    }
}
