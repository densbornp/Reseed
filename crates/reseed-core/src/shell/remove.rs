//! Removes parts of the shell setup again. What is in the home folder goes to the trash, so
//! that it can be restored.

use std::collections::BTreeMap;

use super::*;
use crate::system::Manager;

/// Something that can be removed.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Part {
    /// zsh stays, but is no longer the default shell.
    DefaultShell,
    Zsh,
    OhMyZsh,
    /// One of [`EXTRA_PLUGINS`].
    Plugin(String),
    Starship,
    /// The configuration of Starship.
    Prompt,
    Font(String),
}

impl Part {
    pub fn label(&self) -> &str {
        match self {
            Self::DefaultShell => "zsh as default shell",
            Self::Zsh => "zsh",
            Self::OhMyZsh => "Oh My Zsh",
            Self::Plugin(name) | Self::Font(name) => name,
            Self::Starship => "Starship",
            Self::Prompt => "starship.toml",
        }
    }

    /// This one goes too when `other` is removed.
    pub fn belongs_to(&self, other: &Self) -> bool {
        matches!(
            (self, other),
            (Self::DefaultShell, Self::Zsh) | (Self::Plugin(_), Self::OhMyZsh)
        )
    }
}

/// What is installed, and why it can't be removed if that is the case.
pub fn removable(state: &State, system: &System) -> Vec<(Part, Option<String>)> {
    let mut parts = Vec::new();
    if let Some((_, true)) = state.login {
        parts.push((Part::DefaultShell, None));
    }
    let no_manager = || Some("Your package manager is not supported.".to_string());
    if state.zsh {
        let reason = if system.manager.is_none() {
            no_manager()
        } else if state.login.is_none() {
            Some("Your account is managed elsewhere and may need it.".into())
        } else if state.others_use_zsh {
            Some("Another account on this computer uses it.".into())
        } else {
            None
        };
        parts.push((Part::Zsh, reason));
    }
    if state.oh_my_zsh {
        parts.push((Part::OhMyZsh, None));
    }
    let plugins = state.plugins.iter().cloned();
    parts.extend(plugins.map(|name| (Part::Plugin(name), None)));
    if let Some(path) = &state.starship {
        let reason = match origin(path, &state.home) {
            Origin::Package if system.manager.is_none() => no_manager(),
            Origin::Unknown => Some(format!(
                "It was installed in a different way: {}",
                path.display()
            )),
            _ => None,
        };
        parts.push((Part::Starship, reason));
    }
    if state.prompt {
        parts.push((Part::Prompt, None));
    }
    let fonts = state.own_fonts.keys().cloned();
    parts.extend(fonts.map(|name| (Part::Font(name), None)));
    parts
}

enum Origin {
    Home,
    /// Where the installer of Starship puts it.
    Local,
    Package,
    Unknown,
}

const LOCAL_STARSHIP: &str = "/usr/local/bin/starship";

fn origin(starship: &Path, home: &Path) -> Origin {
    if starship == home.join(STARSHIP) {
        return Origin::Home;
    }
    match starship.to_str() {
        Some(LOCAL_STARSHIP) => Origin::Local,
        Some("/usr/bin/starship" | "/bin/starship") => Origin::Package,
        _ => Origin::Unknown,
    }
}

/// Steps that remove the chosen parts, as far as they are [`removable`].
pub fn plan_removal(state: &State, chosen: &HashSet<Part>, system: &System) -> Vec<Step> {
    let free = removable(state, system).into_iter();
    let free: Vec<Part> = free
        .filter(|(_, reason)| reason.is_none())
        .map(|(part, _)| part)
        .collect();
    let goes = |part: &&Part| {
        let mut chosen = free.iter().filter(|f| chosen.contains(f));
        chosen.any(|c| c == *part || part.belongs_to(c))
    };
    let parts: Vec<Part> = free.iter().filter(goes).cloned().collect();
    let has = |part: Part| parts.contains(&part);
    let home = &state.home;
    let undo = Undo {
        oh_my_zsh: has(Part::OhMyZsh),
        plugins: parts
            .iter()
            .filter_map(|p| match p {
                Part::Plugin(name) => Some(name.clone()),
                _ => None,
            })
            .collect(),
        starship: has(Part::Starship),
    };

    let step = |title: String, task| Step {
        title,
        work: Work::Shell(task),
    };
    let mut steps = Vec::new();
    // First, so that new terminals never look for something that is gone.
    if undo.changes(home) {
        let task = Task::UndoZshrc {
            home: home.clone(),
            undo: undo.clone(),
        };
        steps.push(step("Clean up .zshrc".into(), task));
    }
    let mut fonts = false;
    for part in &parts {
        let paths = match part {
            Part::OhMyZsh => vec![home.join(OH_MY_ZSH)],
            // Inside the folder that is removed.
            Part::Plugin(_) if undo.oh_my_zsh => continue,
            Part::Plugin(name) => vec![plugin_folder(home, name)],
            Part::Starship
                if matches!(
                    state.starship.as_deref().map(|p| origin(p, home)),
                    Some(Origin::Home)
                ) =>
            {
                vec![home.join(STARSHIP)]
            }
            Part::Prompt => vec![home.join(PROMPT)],
            Part::Font(name) => {
                fonts = true;
                state.own_fonts.get(name).cloned().unwrap_or_default()
            }
            // Need root rights.
            Part::DefaultShell | Part::Zsh | Part::Starship => continue,
        };
        let kind = if matches!(part, Part::Font(_)) {
            "the font "
        } else {
            ""
        };
        let task = Task::Trash {
            paths,
            home: home.clone(),
            undo: undo.clone(),
        };
        steps.push(step(format!("Remove {kind}{}", part.label()), task));
    }
    if fonts && find_tool("fc-cache").is_some() {
        steps.push(run_step("Update the list of fonts", "fc-cache", Vec::new()));
    }
    steps.extend(system_removal(state, &parts, system));
    steps
}

fn system_removal(state: &State, parts: &[Part], system: &System) -> Option<Step> {
    let mut titles = Vec::new();
    let mut commands: Vec<Vec<String>> = Vec::new();
    let mut packages = Vec::new();
    let starship = state
        .starship
        .as_deref()
        .filter(|_| parts.contains(&Part::Starship));
    let starship = starship.map(|path| origin(path, &state.home));
    if matches!(starship, Some(Origin::Package)) {
        packages.push("starship");
    }
    if parts.contains(&Part::Zsh) {
        packages.push("zsh");
    }
    let manager = system.manager.filter(|_| !packages.is_empty());
    let words = |command: &[&str]| -> Vec<String> {
        let words = command.iter().chain(&packages);
        words.map(ToString::to_string).collect()
    };
    // Before zsh is removed, because nobody could log in with a shell that doesn't exist.
    if parts.contains(&Part::DefaultShell)
        && let Some((user, true)) = &state.login
    {
        let shell = ["/bin/bash", "/usr/bin/bash", "/bin/sh"];
        let shell = shell.iter().find(|s| Path::new(s).is_file())?;
        let words = [usermod()?, "--shell", shell, user];
        commands.push(words.map(String::from).into());
        let name = shell.rsplit('/').next().unwrap_or(shell);
        titles.push(format!("make {name} the default shell"));
    }
    if matches!(starship, Some(Origin::Local)) {
        commands.push(["/bin/rm", "--", LOCAL_STARSHIP].map(String::from).into());
        titles.push("remove Starship".into());
    }
    if let Some(manager) = manager {
        let (check, remove) = remove_commands(manager);
        if !commands.is_empty() {
            // If other packages need zsh, nothing is changed.
            commands.insert(0, words(check));
        }
        commands.push(words(remove));
        titles.push(format!("remove {}", packages.join(" and ")));
    }
    root_step(&titles, commands)
}

/// A check that changes nothing, and the removal. Both refuse if other packages need it.
/// `dnf`, `apt` and `zypper` would remove those too.
fn remove_commands(manager: Manager) -> (&'static [&'static str], &'static [&'static str]) {
    match manager {
        Manager::Apt => (
            &["/usr/bin/dpkg", "--dry-run", "--remove"],
            &["/usr/bin/dpkg", "--remove"],
        ),
        Manager::Dnf | Manager::Zypper => (
            &["/usr/bin/rpm", "--erase", "--test"],
            &["/usr/bin/rpm", "--erase"],
        ),
        Manager::Pacman => (
            &["/usr/bin/pacman", "-R", "--print"],
            &["/usr/bin/pacman", "-R", "--noconfirm"],
        ),
    }
}

// ---- fonts ----------------------------------------------------------------------

/// Fonts in the home folder with their files, or the folder if Reseed created it.
pub(super) fn own_fonts(home: &Path) -> BTreeMap<String, Vec<PathBuf>> {
    let mut fonts: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    let ours = home.join(FONTS);
    let known = |name: &str| FONT_NAMES.iter().any(|(download, _)| *download == name);
    let folders = std::fs::read_dir(&ours).into_iter().flatten().flatten();
    for entry in folders {
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type().is_ok_and(|t| t.is_dir()) && known(&name) {
            fonts.insert(name, vec![entry.path()]);
        }
    }
    let ours: Vec<PathBuf> = fonts.values().flatten().cloned().collect();
    for folder in home_font_folders(home) {
        find_fonts(&folder, 6, &mut |font, path| {
            if !ours.iter().any(|o| path.starts_with(o)) {
                fonts.entry(font.into()).or_default().push(path);
            }
        });
    }
    for paths in fonts.values_mut() {
        paths.sort();
        paths.dedup();
    }
    fonts
}

// ---- trash ----------------------------------------------------------------------

pub(super) fn trash(paths: &[PathBuf], home: &Path, undo: &Undo) -> Result<Vec<String>, String> {
    // Otherwise every new terminal would start with an error.
    if undo.changes(home) {
        return Err("Not removed, because .zshrc still uses it.".into());
    }
    let trash = system::data_home()
        .unwrap_or_else(|| home.join(".local/share"))
        .join("Trash");
    let mut lines = Vec::new();
    for path in paths {
        // Doesn't follow links: only the link itself is moved.
        if path.symlink_metadata().is_err() {
            lines.push(format!("{} is already gone", path.display()));
            continue;
        }
        move_to(path, &trash)?;
        lines.push(format!("{} is now in the trash", path.display()));
    }
    Ok(lines)
}

/// As described in the Trash specification of freedesktop.org.
fn move_to(path: &Path, trash: &Path) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::DirBuilderExt;
    let (files, infos) = (trash.join("files"), trash.join("info"));
    for folder in [&files, &infos] {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)
            .map_err(|e| error(folder, &e))?;
    }
    let mut address = String::new();
    for byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(byte) {
            address.push(char::from(*byte));
        } else {
            address.push_str(&format!("%{byte:02X}"));
        }
    }
    let time = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S");
    let text = format!("[Trash Info]\nPath={address}\nDeletionDate={time}\n");
    let name = path.file_name().ok_or("no name")?.to_string_lossy();
    for number in 1..1000 {
        let name = if number == 1 {
            name.to_string()
        } else {
            format!("{name}.{number}")
        };
        let (target, info) = (files.join(&name), infos.join(format!("{name}.trashinfo")));
        if target.symlink_metadata().is_ok() {
            continue;
        }
        // Creating it reserves the name.
        let mut file = match File::create_new(&info) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(error(&info, &e)),
        };
        let result = file
            .write_all(text.as_bytes())
            .and_then(|()| std::fs::rename(path, &target));
        return result.map_err(|e| {
            let _ = std::fs::remove_file(&info);
            format!("{} can't be moved to the trash: {e}", path.display())
        });
    }
    Err("The trash is too full.".into())
}

// ---- .zshrc ---------------------------------------------------------------------

/// What `.zshrc` should not load any more.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Undo {
    pub oh_my_zsh: bool,
    pub plugins: Vec<String>,
    pub starship: bool,
}

impl Undo {
    fn changes(&self, home: &Path) -> bool {
        std::fs::read_to_string(zshrc(home)).is_ok_and(|old| self.edit(&old) != old)
    }

    pub(super) fn clean(&self, home: &Path) -> Result<Option<PathBuf>, String> {
        let path = zshrc(home);
        let old = std::fs::read_to_string(&path).map_err(|e| error(&path, &e))?;
        let new = self.edit(&old);
        if new == old {
            return Ok(None);
        }
        check_syntax(&new)?;
        replace(&path, &new)
    }

    /// The opposite of [`super::edit`]. The search path stays, other programs may need it.
    fn edit(&self, old: &str) -> String {
        let mut lines: Vec<String> = old.lines().map(Into::into).collect();
        if let Some(end) = lines.iter().position(|l| loads(l))
            && let Some((from, to, mut names)) = plugins(&lines[..end])
        {
            let before = names.len();
            names.retain(|n| !self.plugins.contains(n));
            if self.oh_my_zsh {
                lines.drain(from..=to);
            } else if names.len() < before {
                lines.splice(from..=to, [format!("plugins=({})", names.join(" "))]);
            }
        }
        let mut kept: Vec<String> = Vec::new();
        for line in lines {
            let text = line.trim_start();
            let settings = ["export ZSH=", "ZSH=", "ZSH_THEME="];
            let comments = [OH_MY_ZSH_COMMENT, THEME_COMMENT];
            let heading = (self.oh_my_zsh && text == OH_MY_ZSH_COMMENT)
                || (self.starship && text == STARSHIP_COMMENT);
            let gone = (self.oh_my_zsh
                && (loads(text)
                    || comments.contains(&text)
                    || settings.iter().any(|s| text.starts_with(s))))
                || (self.starship && (text == STARSHIP_COMMENT || starts_starship(text)));
            if !gone {
                kept.push(line);
            } else if text.len() < line.len() {
                // Probably inside of an `if`, which must not become empty.
                let indent = &line[..line.len() - text.len()];
                kept.push(format!("{indent}:"));
            } else if heading && kept.last().is_some_and(String::is_empty) {
                kept.pop();
            }
        }
        let new = kept.join("\n");
        if new.trim_end() == old.trim_end() {
            old.into()
        } else if new.trim().is_empty() {
            String::new()
        } else {
            new + "\n"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Undo {
        Undo {
            oh_my_zsh: true,
            plugins: Vec::new(),
            starship: true,
        }
    }

    #[test]
    fn undoes_the_changes_in_a_zshrc() {
        for old in ["", "alias a=b\n", "# mine\n\nalias a=b\nexport X=1\n"] {
            assert_eq!(all().edit(&edit(old, false)), old);
        }
        // Other programs may be there too.
        let path = "export PATH=\"$HOME/.local/bin:$PATH\"\n";
        assert_eq!(all().edit(&edit("", true)), path);

        let new = edit("", false);
        assert_eq!(Undo::default().edit(&new), new);
        let starship = Undo {
            starship: true,
            ..Undo::default()
        };
        let half = starship.edit(&new);
        assert!(half.ends_with("source \"$ZSH/oh-my-zsh.sh\"\n"), "{half}");
        assert_eq!(edit(&half, false), new);
    }

    #[test]
    fn keeps_the_other_lines_of_a_zshrc() {
        let old = "export ZSH=~/.oh-my-zsh\n# ZSH_THEME=\"x\"\nZSH_THEME=\"y\"\nplugins=(\n  rust\n  \
                   zsh-autosuggestions\n)\nsource $ZSH/oh-my-zsh.sh\nalias ll='ls -l'\n\
                   if true; then\n  eval \"$(starship init zsh)\"\nfi\n";
        assert_eq!(
            all().edit(old),
            "# ZSH_THEME=\"x\"\nalias ll='ls -l'\nif true; then\n  :\nfi\n"
        );
        let plugin = Undo {
            plugins: vec!["zsh-autosuggestions".into()],
            ..Undo::default()
        };
        let new = plugin.edit(old);
        assert!(new.contains("\nplugins=(rust)\nsource $ZSH"), "{new}");
        assert_eq!(plugin.edit(&new), new);
    }

    fn system(manager: Option<Manager>) -> System {
        System {
            name: String::new(),
            manager,
        }
    }

    #[test]
    fn plans_only_what_was_chosen() {
        let system = system(Some(Manager::Dnf));
        let mut state = State {
            home: "/nobody".into(),
            zsh: true,
            git: true,
            login: Some(("me".into(), true)),
            oh_my_zsh: true,
            plugins: EXTRA_PLUGINS.map(String::from).into(),
            starship: Some("/nobody/.local/bin/starship".into()),
            prompt: true,
            own_fonts: [("Hack".into(), vec!["/nobody/Hack".into()])].into(),
            ..State::default()
        };
        let titles = |state: &State, parts: &[Part]| -> Vec<String> {
            let steps = plan_removal(state, &parts.iter().cloned().collect(), &system);
            let steps = steps.into_iter().map(|s| s.title);
            steps.filter(|t| t != "Update the list of fonts").collect()
        };
        assert_eq!(removable(&state, &system).len(), 8);
        assert!(titles(&state, &[]).is_empty());
        assert_eq!(
            titles(&state, &[Part::OhMyZsh, Part::Starship]),
            ["Remove Oh My Zsh", "Remove Starship"]
        );
        let plugin = Part::Plugin("zsh-autosuggestions".into());
        assert_eq!(titles(&state, &[plugin]), ["Remove zsh-autosuggestions"]);
        let font = Part::Font("Hack".into());
        assert_eq!(titles(&state, &[font]), ["Remove the font Hack"]);
        let missing = Part::Font("Agave".into());
        assert!(titles(&state, &[missing]).is_empty());

        // The shell changes before zsh is gone.
        let steps = plan_removal(&state, &[Part::Zsh].into(), &system);
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].title, "Make bash the default shell and remove zsh");
        let text = steps[0].describe();
        assert!(
            text.contains("--erase --test zsh && ")
                && text.contains("/bash me && /usr/bin/rpm --erase zsh"),
            "{text}"
        );

        state.starship = Some(LOCAL_STARSHIP.into());
        let steps = plan_removal(&state, &[Part::Starship].into(), &system);
        assert!(
            steps[0]
                .describe()
                .ends_with("/bin/rm -- /usr/local/bin/starship")
        );
        state.starship = Some("/nobody/.cargo/bin/starship".into());
        assert!(titles(&state, &[Part::Starship]).is_empty());

        state.others_use_zsh = true;
        assert!(titles(&state, &[Part::Zsh]).is_empty());
        state.others_use_zsh = false;
        // It may be needed to log in.
        state.login = None;
        assert!(titles(&state, &[Part::Zsh]).is_empty());
    }

    #[test]
    fn moves_to_the_trash() {
        let dir = std::env::temp_dir().join(format!("reseed-trash-{}", std::process::id()));
        let trash = dir.join("Trash");
        for text in ["one", "two"] {
            std::fs::create_dir_all(dir.join("a ü")).unwrap();
            std::fs::write(dir.join("a ü/file"), text).unwrap();
            move_to(&dir.join("a ü"), &trash).unwrap();
        }
        assert!(!dir.join("a ü").exists());
        let read = |path: &str| std::fs::read_to_string(trash.join(path)).unwrap();
        assert_eq!(read("files/a ü/file"), "one");
        assert_eq!(read("files/a ü.2/file"), "two");
        let info = read("info/a ü.trashinfo");
        assert!(info.starts_with("[Trash Info]\nPath=/"), "{info}");
        assert!(info.contains("/a%20%C3%BC\nDeletionDate=2"), "{info}");

        assert!(move_to(&dir.join("missing"), &trash).is_err());
        assert!(!trash.join("info/missing.trashinfo").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn finds_fonts_that_can_be_removed() {
        let home = std::env::temp_dir().join(format!("reseed-home-fonts-{}", std::process::id()));
        let ours = home.join(FONTS);
        for file in [
            "Hack/HackNerdFont-Bold.ttf",
            "Hack/HackNerdFont-Regular.ttf",
        ] {
            std::fs::create_dir_all(ours.join("Hack")).unwrap();
            std::fs::write(ours.join(file), "").unwrap();
        }
        let loose = home.join(".fonts/AgaveNerdFont-Bold.ttf");
        std::fs::create_dir_all(home.join(".fonts")).unwrap();
        std::fs::write(&loose, "").unwrap();
        std::fs::write(home.join(".fonts/Mine.ttf"), "").unwrap();
        let fonts = own_fonts(&home);
        assert_eq!(fonts.get("Hack"), Some(&vec![ours.join("Hack")]));
        assert_eq!(fonts.get("Agave"), Some(&vec![loose]));
        std::fs::remove_dir_all(&home).unwrap();
    }
}
