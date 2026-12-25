//! Sets up a fixed selection for the shell: zsh, Oh My Zsh with some plugins, the Starship
//! prompt and Nerd Fonts. Nothing here changes the system except [`run`], which carries out
//! the steps that [`plan`] and [`plan_removal`] return.

use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::install::{Event, NewFile, STOPPED, Stop, client, command, download, web_error};
use crate::restore::{Step, Work, is_root, quote};
use crate::scan::output;
use crate::system::{self, System, find_tool, home};

mod remove;

pub use remove::{Part, Undo, plan_removal, removable};

/// The last one has to stay at the end, says its documentation.
pub const PLUGINS: [&str; 5] = [
    "git",
    "docker",
    "docker-compose",
    "zsh-autosuggestions",
    "zsh-syntax-highlighting",
];
/// These are not part of Oh My Zsh.
const EXTRA_PLUGINS: [&str; 2] = ["zsh-autosuggestions", "zsh-syntax-highlighting"];

const API: &str = "https://api.github.com/repos";

// ---- what is there --------------------------------------------------------------

/// How the shell is set up at the moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    pub home: PathBuf,
    pub zsh: bool,
    pub git: bool,
    /// Name of the user, and whether zsh is their shell. `None` if it can't be changed here.
    pub login: Option<(String, bool)>,
    pub oh_my_zsh: bool,
    /// Installed ones of [`EXTRA_PLUGINS`].
    pub plugins: Vec<String>,
    pub starship: Option<PathBuf>,
    /// `.zshrc` loads all of it.
    pub zshrc: bool,
    /// Starship has a configuration file.
    pub prompt: bool,
    /// Nerd Fonts that are installed, by the name of their download.
    pub fonts: HashSet<String>,
    /// Those of them that are in the home folder, with their files or folder.
    pub own_fonts: BTreeMap<String, Vec<PathBuf>>,
    /// Another account has zsh as its shell.
    pub others_use_zsh: bool,
}

impl State {
    pub fn read() -> Option<Self> {
        let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
        let mut state = Self::read_from(home()?);
        state.zsh = find_tool("zsh").is_some();
        state.git = find_tool("git").is_some();
        state.starship = find_tool("starship").or(state.starship);
        let id = user_id()?;
        state.login = login(&passwd, id);
        state.others_use_zsh = others_use_zsh(&passwd, id);
        state.zshrc = state.is_configured();
        Some(state)
    }

    fn read_from(home: PathBuf) -> Self {
        let starship = home.join(STARSHIP);
        let plugin = |name: &&&str| plugin_folder(&home, name).join(".git").exists();
        let fonts = std::fs::read_dir(home.join(FONTS)).into_iter().flatten();
        let fonts = fonts.flatten().map(|e| e.file_name());
        Self {
            oh_my_zsh: home.join(OH_MY_ZSH).join("oh-my-zsh.sh").is_file(),
            plugins: EXTRA_PLUGINS
                .iter()
                .filter(plugin)
                .map(ToString::to_string)
                .collect(),
            starship: starship.is_file().then_some(starship),
            prompt: home.join(PROMPT).is_file(),
            fonts: fonts
                .map(|name| name.to_string_lossy().into_owned())
                // Unfinished ones are hidden.
                .filter(|name| !name.starts_with('.'))
                .chain(installed_fonts(&home))
                .collect(),
            own_fonts: remove::own_fonts(&home),
            home,
            ..Self::default()
        }
    }

    fn is_configured(&self) -> bool {
        std::fs::read_to_string(zshrc(&self.home)).is_ok_and(|old| edit(&old, false) == old)
    }

    pub fn has_plugin(&self, name: &str) -> bool {
        if EXTRA_PLUGINS.contains(&name) {
            self.plugins.iter().any(|p| p == name)
        } else {
            self.oh_my_zsh
        }
    }
}

const OH_MY_ZSH: &str = ".oh-my-zsh";
const STARSHIP: &str = ".local/bin/starship";
const PROMPT: &str = ".config/starship.toml";
const FONTS: &str = ".local/share/fonts/NerdFonts";

fn plugin_folder(home: &Path, name: &str) -> PathBuf {
    home.join(OH_MY_ZSH).join("custom/plugins").join(name)
}

fn zshrc(home: &Path) -> PathBuf {
    std::env::var_os("ZDOTDIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.into())
        .join(".zshrc")
}

fn user_id() -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    Some(std::fs::metadata("/proc/self").ok()?.uid())
}

/// Accounts that are not in this file, e.g. those of a company, are managed elsewhere.
fn login(passwd: &str, id: u32) -> Option<(String, bool)> {
    let id = id.to_string();
    let user = passwd
        .lines()
        .map(|l| l.split(':').collect::<Vec<_>>())
        .find(|fields| fields.len() == 7 && fields[2] == id)?;
    // It becomes part of a command.
    let valid = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
    let name = user[0];
    if name.is_empty() || name.starts_with('-') || !name.chars().all(valid) {
        return None;
    }
    Some((name.into(), user[6].ends_with("/zsh")))
}

fn others_use_zsh(passwd: &str, id: u32) -> bool {
    let id = id.to_string();
    let users = passwd.lines().map(|l| l.split(':').collect::<Vec<_>>());
    let mut others = users.filter(|f| f.get(2) != Some(&id.as_str()));
    others.any(|f| f.last().is_some_and(|shell| shell.ends_with("/zsh")))
}

// ---- installed fonts ------------------------------------------------------------

/// Name of each download, and how the names of its fonts start. From `fonts.json` of the
/// Nerd Fonts project, which had to rename some of them.
/// "Literation" is shortened, because that download also contains LiterationSans.
#[rustfmt::skip]
const FONT_NAMES: [(&str, &str); 72] = [
    ("0xProto", "0xProto"),
    ("3270", "3270"),
    ("AdwaitaMono", "AdwaitaMono"),
    ("Agave", "Agave"),
    ("AnnotationMono", "AnnotationM"),
    ("AnonymousPro", "AnonymicePro"),
    ("Arimo", "Arimo"),
    ("AtkinsonHyperlegibleMono", "AtkynsonMono"),
    ("AurulentSansMono", "AurulentSansM"),
    ("BigBlueTerminal", "BigBlueTerm"),
    ("BitstreamVeraSansMono", "BitstromWera"),
    ("CascadiaCode", "CaskaydiaCove"),
    ("CascadiaMono", "CaskaydiaMono"),
    ("CodeNewRoman", "CodeNewRoman"),
    ("ComicShannsMono", "ComicShannsMono"),
    ("CommitMono", "CommitMono"),
    ("Cousine", "Cousine"),
    ("D2Coding", "D2KodingLigature"),
    ("DaddyTimeMono", "DaddyTimeMono"),
    ("DejaVuSansMono", "DejaVuSansM"),
    ("DepartureMono", "DepartureMono"),
    ("DroidSansMono", "DroidSansM"),
    ("EnvyCodeR", "EnvyCodeR"),
    ("FantasqueSansMono", "FantasqueSansM"),
    ("FiraCode", "FiraCode"),
    ("FiraMono", "FiraMono"),
    ("GeistMono", "GeistMono"),
    ("Go-Mono", "GoMono"),
    ("Gohu", "GohuFont"),
    ("GoogleSansCode", "GoogleSansCode"),
    ("Hack", "Hack"),
    ("Hasklig", "Hasklug"),
    ("HeavyData", "HeavyData"),
    ("Hermit", "Hurmit"),
    ("iA-Writer", "iMWriting"),
    ("IBMPlexMono", "BlexMono"),
    ("Inconsolata", "Inconsolata"),
    ("InconsolataGo", "InconsolataGo"),
    ("InconsolataLGC", "Inconsolata LGC"),
    ("IntelOneMono", "IntoneMono"),
    ("Iosevka", "Iosevka"),
    ("IosevkaTerm", "IosevkaTerm"),
    ("IosevkaTermSlab", "IosevkaTermSlab"),
    ("JetBrainsMono", "JetBrainsMono"),
    ("Lekton", "Lekton"),
    ("LiberationMono", "Literation"),
    ("Lilex", "Lilex"),
    ("MartianMono", "MartianMono"),
    ("Meslo", "MesloLG"),
    ("Monaspace", "Monaspice"),
    ("Monofur", "Monofur"),
    ("Monoid", "Monoid"),
    ("Mononoki", "Mononoki"),
    ("MPlus", "M+"),
    ("NerdFontsSymbolsOnly", "Symbols"),
    ("Noto", "Noto"),
    ("OpenDyslexic", "OpenDyslexic"),
    ("Overpass", "Overpass"),
    ("ProFont", "ProFont"),
    ("ProggyClean", "ProggyClean"),
    ("Recursive", "RecMono"),
    ("RobotoMono", "RobotoMono"),
    ("ShareTechMono", "ShureTechMono"),
    ("SourceCodePro", "SauceCodePro"),
    ("SpaceMono", "SpaceMono"),
    ("Terminus", "Terminess"),
    ("Tinos", "Tinos"),
    ("Ubuntu", "Ubuntu"),
    ("UbuntuMono", "UbuntuMono"),
    ("UbuntuSans", "UbuntuSans"),
    ("VictorMono", "VictorMono"),
    ("ZedMono", "ZedMono"),
];

/// Downloads whose fonts are installed, no matter how they got there.
fn installed_fonts(home: &Path) -> HashSet<String> {
    let mut fonts = HashSet::new();
    let system = ["/usr/share/fonts", "/usr/local/share/fonts"].map(PathBuf::from);
    for folder in home_font_folders(home).into_iter().chain(system) {
        find_fonts(&folder, 6, &mut |font, _| {
            fonts.insert(font.into());
        });
    }
    fonts
}

fn home_font_folders(home: &Path) -> Vec<PathBuf> {
    let mut folders = vec![home.join(".local/share/fonts"), home.join(".fonts")];
    let other = system::data_home().map(|d| d.join("fonts"));
    folders.extend(other.filter(|o| *o != folders[0]));
    folders
}

fn find_fonts(folder: &Path, depth: u32, found: &mut dyn FnMut(&'static str, PathBuf)) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Hidden ones may be unfinished.
        if name.starts_with('.') {
            continue;
        }
        // Follows links to files, but not to folders, which could lead in a circle.
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            if depth > 0 {
                find_fonts(&entry.path(), depth - 1, found);
            }
        } else if let Some(font) = font_of(&name) {
            found(font, entry.path());
        }
    }
}

/// The download that contains a font file, like "Meslo" for "MesloLGSNerdFont-Bold.ttf".
fn font_of(file: &str) -> Option<&'static str> {
    // Before version 3, the names contained spaces.
    let plain = |text: &str| text.to_lowercase().replace([' ', '-', '_'], "");
    let file = plain(file);
    if ![".ttf", ".otf"].iter().any(|e| file.ends_with(e)) {
        return None;
    }
    let (font, _) = file.split_once("nerdfont")?;
    let names = FONT_NAMES
        .iter()
        .flat_map(|(download, fonts)| [(*download, plain(download)), (*download, plain(fonts))]);
    // The longest one, because "UbuntuMono" also starts with "Ubuntu".
    names
        .filter(|(_, start)| font.starts_with(start.as_str()))
        .max_by_key(|(_, start)| start.len())
        .map(|(download, _)| download)
}

// ---- what is available ----------------------------------------------------------

/// A file of a GitHub release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

/// What can be chosen. Each part is an error text if it could not be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offers {
    /// Only needed if it isn't installed.
    pub starship: Result<Download, String>,
    pub presets: Result<Vec<String>, String>,
    pub fonts: Result<Vec<Download>, String>,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
    /// "sha256:…"
    digest: Option<String>,
}

impl Asset {
    /// Only files with a checksum are offered. `ending` is removed from the name.
    fn download(self, ending: &str) -> Option<Download> {
        let name = self.name.strip_suffix(ending)?;
        let sha256 = self.digest?.strip_prefix("sha256:")?.to_lowercase();
        let valid = is_name(name) && sha256.len() == 64;
        valid.then(|| Download {
            name: name.into(),
            url: self.browser_download_url,
            size: self.size,
            sha256,
        })
    }
}

/// These names become part of commands and paths.
fn is_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// Asks GitHub, and the installed Starship for its presets.
pub async fn offers(starship: Option<PathBuf>) -> Offers {
    let prompt = async {
        match starship {
            Some(program) => {
                let list = output(&program.to_string_lossy(), &["preset", "--list"], false).await;
                let list = list.map(|l| names(l.lines())).map_err(|e| e.to_string());
                (Err("It is already installed.".into()), list)
            }
            None => match latest("starship/starship").await {
                Ok(release) => {
                    let presets = presets(&release.tag_name).await;
                    (starship_download(release), presets)
                }
                Err(e) => (Err(e.clone()), Err(e)),
            },
        }
    };
    let fonts = async {
        let release = latest("ryanoasis/nerd-fonts").await?;
        let fonts = release.assets.into_iter();
        let mut fonts: Vec<Download> = fonts.filter_map(|a| a.download(".tar.xz")).collect();
        fonts.sort_by_key(|f| f.name.to_lowercase());
        Ok(fonts)
    };
    let ((starship, presets), fonts) = tokio::join!(prompt, fonts);
    Offers {
        starship,
        presets,
        fonts,
    }
}

async fn latest(repository: &str) -> Result<Release, String> {
    get(&format!("{API}/{repository}/releases/latest")).await
}

async fn get<T: serde::de::DeserializeOwned>(url: &str) -> Result<T, String> {
    let response = client(url)?.get(url).send().await;
    let response = response
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| web_error(&e))?;
    response.json().await.map_err(|e| web_error(&e))
}

fn starship_download(release: Release) -> Result<Download, String> {
    // This variant runs on every distribution.
    let name = format!("starship-{}-unknown-linux-musl", std::env::consts::ARCH);
    let mut files = release.assets.into_iter();
    files
        .find_map(|a| a.download(".tar.gz").filter(|d| d.name == name))
        .ok_or_else(|| "Starship offers no program for this type of computer.".into())
}

/// The program contains them too, but it isn't installed yet.
async fn presets(tag: &str) -> Result<Vec<String>, String> {
    #[derive(Deserialize)]
    struct Entry {
        name: String,
    }
    if !is_name(tag) {
        return Err("Starship has an unexpected version.".into());
    }
    let folder = "starship/starship/contents/docs/public/presets/toml";
    let files: Vec<Entry> = get(&format!("{API}/{folder}?ref={tag}")).await?;
    let files = files.iter().filter_map(|f| f.name.strip_suffix(".toml"));
    Ok(names(files))
}

fn names<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut names: Vec<String> = lines
        .map(str::trim)
        .filter(|l| is_name(l))
        .map(Into::into)
        .collect();
    names.sort();
    names
}

/// What a preset looks like, and whether it needs a Nerd Font. Empty for unknown ones.
pub fn describe_preset(name: &str) -> (&'static str, bool) {
    match name {
        "bracketed-segments" => ("Every part in brackets", false),
        "catppuccin-powerline" => ("Coloured bar in Catppuccin colours", true),
        "gruvbox-rainbow" => ("Coloured bar in warm Gruvbox colours", true),
        "jetpack" => ("Minimal, with details on the right", true),
        "nerd-font-symbols" => ("Default look with Nerd Font symbols", true),
        "no-empty-icons" => ("Hides symbols of tools that are not installed", false),
        "no-nerd-font" => ("Default look without special symbols", false),
        "no-runtime-versions" => ("Hides versions of programming languages", false),
        "pastel-powerline" => ("Coloured bar in pastel colours", true),
        "plain-text-symbols" => ("Only plain text, for simple terminals", false),
        "pure-preset" => ("Two plain lines like the Pure prompt", false),
        "tokyo-night" => ("Coloured bar in cool blue colours", true),
        _ => ("", false),
    }
}

/// "gruvbox-rainbow" becomes "Gruvbox Rainbow".
pub fn preset_title(name: &str) -> String {
    let words = name.trim_end_matches("-preset").split('-');
    let words = words.map(|w| {
        let mut chars = w.chars();
        let first = chars.next().map(|c| c.to_ascii_uppercase());
        first.into_iter().chain(chars).collect::<String>()
    });
    words.collect::<Vec<_>>().join(" ")
}

// ---- planning -------------------------------------------------------------------

/// What the user selected besides the fixed parts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choice {
    /// Make zsh the shell that new terminals start.
    pub default_shell: bool,
    pub preset: Option<String>,
    pub fonts: HashSet<String>,
}

/// Work that needs more than a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Task {
    Starship {
        from: Download,
        target: PathBuf,
    },
    Font {
        from: Download,
        target: PathBuf,
    },
    Preset {
        name: String,
        home: PathBuf,
    },
    Zshrc {
        home: PathBuf,
    },
    /// Removes what `Zshrc` added.
    UndoZshrc {
        home: PathBuf,
        undo: Undo,
    },
    /// Moves files and folders to the trash, if `.zshrc` doesn't need them any more.
    Trash {
        paths: Vec<PathBuf>,
        home: PathBuf,
        undo: Undo,
    },
}

/// Why nothing can be set up: Starship is missing and could not be found on GitHub. The other
/// parts would be left half done without it.
pub fn problem<'a>(state: &State, offers: &'a Offers) -> Option<&'a str> {
    let error = offers.starship.as_ref().err();
    error
        .filter(|_| state.starship.is_none())
        .map(String::as_str)
}

/// Steps for everything that is missing or was chosen. None if there is a [`problem`].
pub fn plan(state: &State, offers: Option<&Offers>, choice: &Choice, system: &System) -> Vec<Step> {
    if offers.is_some_and(|o| problem(state, o).is_some()) {
        return Vec::new();
    }
    let home = &state.home;
    let mut steps: Vec<Step> = system_step(state, choice, system).into_iter().collect();
    if !state.oh_my_zsh {
        let target = home.join(OH_MY_ZSH);
        steps.push(clone("Oh My Zsh", "ohmyzsh/ohmyzsh", &target));
    }
    for name in EXTRA_PLUGINS {
        if !state.has_plugin(name) {
            let target = plugin_folder(home, name);
            let repository = format!("zsh-users/{name}");
            steps.push(clone(name, &repository, &target));
        }
    }
    let step = |title: String, task| Step {
        title,
        work: Work::Shell(task),
    };
    if state.starship.is_none()
        && let Some(Ok(from)) = offers.map(|o| o.starship.as_ref())
    {
        let task = Task::Starship {
            from: from.clone(),
            target: home.join(STARSHIP),
        };
        steps.push(step("Install Starship".into(), task));
    }
    if let Some(name) = &choice.preset {
        let task = Task::Preset {
            name: name.clone(),
            home: home.clone(),
        };
        let title = format!("Use the preset {}", preset_title(name));
        steps.push(step(title, task));
    }
    if !state.zshrc {
        let task = Task::Zshrc { home: home.clone() };
        steps.push(step("Set up .zshrc".into(), task));
    }
    let fonts = offers.and_then(|o| o.fonts.as_ref().ok());
    let fonts = fonts.into_iter().flatten();
    let before = steps.len();
    for font in fonts.filter(|f| choice.fonts.contains(&f.name) && !state.fonts.contains(&f.name)) {
        let task = Task::Font {
            from: font.clone(),
            target: home.join(FONTS).join(&font.name),
        };
        steps.push(step(format!("Install the font {}", font.name), task));
    }
    // Without it, programs find the fonts too, just later.
    if steps.len() > before && find_tool("fc-cache").is_some() {
        let folder = home.join(FONTS).to_string_lossy().into_owned();
        steps.push(run_step("Make the fonts known", "fc-cache", vec![folder]));
    }
    steps
}

fn run_step(title: &str, program: &str, args: Vec<String>) -> Step {
    Step {
        title: title.into(),
        work: Work::Command {
            program: program.into(),
            args,
        },
    }
}

fn clone(name: &str, repository: &str, target: &Path) -> Step {
    let args = [
        "clone".into(),
        "--depth=1".into(),
        format!("https://github.com/{repository}.git"),
        target.to_string_lossy().into_owned(),
    ];
    run_step(&format!("Install {name}"), "git", args.into())
}

/// Everything that needs root rights, in one step so that the password is asked only once.
fn system_step(state: &State, choice: &Choice, system: &System) -> Option<Step> {
    let missing = [("zsh", state.zsh), ("git", state.git)];
    let packages: Vec<&str> = missing
        .iter()
        .filter(|(_, installed)| !installed)
        .map(|(name, _)| *name)
        .collect();
    let mut titles = Vec::new();
    let mut commands: Vec<Vec<String>> = Vec::new();
    if let Some(manager) = system.manager.filter(|_| !packages.is_empty()) {
        let (tool, options) = manager.install_command();
        let words = std::iter::once(tool).chain(options);
        commands.push(
            words
                .chain(packages.iter().copied())
                .map(Into::into)
                .collect(),
        );
        titles.push(format!("install {}", packages.join(" and ")));
    }
    let can_have_zsh = state.zsh || !commands.is_empty();
    if let Some((user, false)) = &state.login
        && choice.default_shell
        && can_have_zsh
    {
        let tool = usermod()?;
        let shell = login_shell();
        if !state.zsh {
            // Some package managers report success although a package is missing. Nobody
            // could log in with a shell that doesn't exist.
            commands.push(["test", "-x", &shell].map(String::from).into());
        }
        let words = [tool, "--shell", &shell, user];
        commands.push(words.map(String::from).into());
        titles.push("make zsh the default shell".into());
    }
    root_step(&titles, commands)
}

fn usermod() -> Option<&'static str> {
    let paths = ["/usr/sbin/usermod", "/usr/bin/usermod"];
    paths.into_iter().find(|p| Path::new(p).exists())
}

/// Runs the commands one after another and stops at the first that fails.
fn root_step(titles: &[String], mut commands: Vec<Vec<String>>) -> Option<Step> {
    let words = match commands.len() {
        0 => return None,
        1 => commands.remove(0),
        _ => {
            let lines: Vec<String> = commands
                .iter()
                .map(|words| words.iter().map(|w| quote(w)).collect::<Vec<_>>().join(" "))
                .collect();
            vec!["/bin/sh".into(), "-c".into(), lines.join(" && ")]
        }
    };
    let title = titles.join(if titles.len() > 2 { ", " } else { " and " });
    Some(Step {
        title: format!("{}{}", title[..1].to_uppercase(), &title[1..]),
        work: Work::Root {
            words,
            ask: !is_root(),
        },
    })
}

/// Other paths than those in this file are not accepted as a login shell everywhere.
fn login_shell() -> String {
    let shells = std::fs::read_to_string("/etc/shells").unwrap_or_default();
    let usual = "/usr/bin/zsh";
    let exists = |s: &&str| s.ends_with("/zsh") && Path::new(s).is_file();
    let mut shells = shells.lines().map(str::trim).filter(exists);
    match shells.next() {
        Some(first) if !Path::new(usual).is_file() => first.into(),
        _ => usual.into(),
    }
}

impl Task {
    pub(crate) fn describe(&self) -> String {
        match self {
            Self::Starship { from, target } => {
                format!(
                    "Download {} and unpack it to {}",
                    from.url,
                    target.display()
                )
            }
            Self::Font { from, target } => {
                format!(
                    "Download {} and unpack the fonts to {}",
                    from.url,
                    target.display()
                )
            }
            Self::Preset { name, home } => {
                format!(
                    "starship preset {name} --output {}",
                    home.join(PROMPT).display()
                )
            }
            Self::Zshrc { home } => format!(
                "Change {} so that it loads Oh My Zsh, plugins=({}) and Starship",
                zshrc(home).display(),
                PLUGINS.join(" ")
            ),
            Self::UndoZshrc { home, undo } => {
                let mut names = Vec::new();
                if undo.oh_my_zsh {
                    names.push("Oh My Zsh");
                } else {
                    names.extend(undo.plugins.iter().map(String::as_str));
                }
                if undo.starship {
                    names.push("Starship");
                }
                format!(
                    "Change {} so that it no longer loads {}",
                    zshrc(home).display(),
                    names.join(" and ")
                )
            }
            Self::Trash { paths, .. } => {
                let paths: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
                format!("Move to the trash: {}", paths.join("\n"))
            }
        }
    }

    pub(crate) fn note(&self) -> Option<&'static str> {
        match self {
            Self::Preset { .. } => Some("An existing file is kept as a copy next to it."),
            Self::Zshrc { .. } => {
                Some("Your own lines and plugins stay. The old file is kept as a copy next to it.")
            }
            Self::Starship { .. } => {
                Some("It is not updated automatically, because it doesn't come from your system.")
            }
            Self::UndoZshrc { .. } => {
                Some("Your own lines stay. The old file is kept as a copy next to it.")
            }
            Self::Trash { paths, .. } if paths.iter().any(|p| p.ends_with(OH_MY_ZSH)) => {
                Some("This includes your own files in its folder \"custom\".")
            }
            Self::Font { .. } | Self::Trash { .. } => None,
        }
    }
}

// ---- carrying it out ------------------------------------------------------------

pub(crate) async fn run(
    task: &Task,
    stop: &Stop,
    report: &(dyn Fn(Event) + Sync),
) -> Result<(), String> {
    match task {
        Task::Starship { from, target } => {
            let (archive, target, stop) = (
                fetch(from, target, stop, report).await?,
                target.clone(),
                stop.clone(),
            );
            blocking(move || unpack_starship(&archive, &target, &stop)).await
        }
        Task::Font { from, target } => {
            // It may have been installed since the page was opened.
            let home = home().ok_or("no home folder")?;
            if target.exists() || installed_fonts(&home).contains(&from.name) {
                report(Event::Line("It is already installed.".into()));
                return Ok(());
            }
            let (archive, target, stop) = (
                fetch(from, target, stop, report).await?,
                target.clone(),
                stop.clone(),
            );
            blocking(move || unpack_fonts(&archive, &target, &stop)).await
        }
        Task::Preset { name, home } => {
            let program = find_tool("starship").unwrap_or_else(|| home.join(STARSHIP));
            let target = home.join(PROMPT);
            let content = preset(&program, name, &target, stop).await?;
            blocking(move || replace(&target, &content))
                .await
                .map(|copy| report_copy(copy, report))
        }
        Task::UndoZshrc { home, undo } => {
            let (home, undo) = (home.clone(), undo.clone());
            blocking(move || undo.clean(&home))
                .await
                .map(|copy| report_copy(copy, report))
        }
        Task::Trash { paths, home, undo } => {
            let (paths, home, undo) = (paths.clone(), home.clone(), undo.clone());
            let lines = blocking(move || remove::trash(&paths, &home, &undo)).await?;
            for line in lines {
                report(Event::Line(line));
            }
            Ok(())
        }
        Task::Zshrc { home } => {
            let home = home.clone();
            blocking(move || set_up_zshrc(&home))
                .await
                .map(|copy| report_copy(copy, report))
        }
    }
}

fn report_copy(copy: Option<PathBuf>, report: &(dyn Fn(Event) + Sync)) {
    if let Some(copy) = copy {
        let text = format!("The old file is now {}", copy.display());
        report(Event::Line(text));
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let result = tokio::task::spawn_blocking(work).await;
    result.map_err(|e| e.to_string())?
}

/// Downloads an archive next to where its content goes. It is deleted when dropped.
async fn fetch(
    from: &Download,
    target: &Path,
    stop: &Stop,
    report: &(dyn Fn(Event) + Sync),
) -> Result<NewFile, String> {
    let mut file = NewFile::create(target).map_err(|e| error(target, &e))?;
    report(Event::Line(format!("Downloading {}", from.url)));
    tokio::select! {
        result = download(&from.url, &mut file, false, report) => result?,
        () = stop.requested() => return Err(STOPPED.into()),
    }
    if file.checksum() != from.sha256 {
        return Err("The download is damaged. Please try again.".into());
    }
    Ok(file)
}

fn error(path: &Path, error: &io::Error) -> String {
    format!("{}: {error}", path.display())
}

fn unpack_starship(archive: &NewFile, target: &Path, stop: &Stop) -> Result<(), String> {
    let from = File::open(&archive.part).map_err(|e| error(&archive.part, &e))?;
    let part = hidden(target);
    let result = (|| {
        let found = unpack(flate2::read::GzDecoder::new(from), stop, |name| {
            (name == "starship").then(|| part.clone())
        })?;
        if found != 1 {
            return Err("The download does not contain Starship.".into());
        }
        make_executable(&part)
            .and_then(|()| std::fs::rename(&part, target))
            .map_err(|e| error(target, &e))
    })();
    if result.is_err() {
        // Usually it doesn't exist.
        let _ = std::fs::remove_file(&part);
    }
    result
}

fn make_executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, PermissionsExt::from_mode(0o755))
}

/// The folder only gets its name once it is complete.
fn unpack_fonts(archive: &NewFile, target: &Path, stop: &Stop) -> Result<(), String> {
    let from = File::open(&archive.part).map_err(|e| error(&archive.part, &e))?;
    let part = hidden(target);
    std::fs::create_dir(&part).map_err(|e| error(&part, &e))?;
    let result = unpack(liblzma::read::XzDecoder::new(from), stop, |name| {
        let ending = Path::new(name).extension()?.to_str()?.to_lowercase();
        matches!(ending.as_str(), "ttf" | "otf").then(|| part.join(name))
    });
    let result = result.and_then(|found| {
        if found == 0 {
            return Err("The download contains no fonts.".into());
        }
        std::fs::rename(&part, target).map_err(|e| error(target, &e))
    });
    if result.is_err() {
        // Only contains what was unpacked above.
        let _ = std::fs::remove_dir_all(&part);
    }
    result
}

/// Name for an unfinished file or folder.
fn hidden(target: &Path) -> PathBuf {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    target.with_file_name(format!(".{name}.{}.new", std::process::id()))
}

/// Unpacks the files that `place` returns a path for and counts them. It is asked with the
/// name without folders, so nothing can end up elsewhere.
fn unpack(
    from: impl Read,
    stop: &Stop,
    place: impl Fn(&str) -> Option<PathBuf>,
) -> Result<usize, String> {
    let damaged = |e: io::Error| format!("The download can't be unpacked: {e}");
    let mut found = 0;
    for entry in tar::Archive::new(from).entries().map_err(damaged)? {
        if stop.is_requested() {
            return Err(STOPPED.into());
        }
        let mut entry = entry.map_err(damaged)?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let path = entry.path().map_err(damaged)?.into_owned();
        let Some(target) = path.file_name().and_then(|n| place(n.to_str()?)) else {
            continue;
        };
        let mut file = File::create_new(&target).map_err(|e| error(&target, &e))?;
        io::copy(&mut entry, &mut file).map_err(|e| error(&target, &e))?;
        found += 1;
    }
    Ok(found)
}

/// Lets Starship write the preset to a file of its own first.
async fn preset(program: &Path, name: &str, target: &Path, stop: &Stop) -> Result<String, String> {
    let folder = target.parent().ok_or("no folder")?;
    std::fs::create_dir_all(folder).map_err(|e| error(folder, &e))?;
    let part = hidden(target);
    let path = part.to_string_lossy().into_owned();
    let args = ["preset", name, "--output", &path].map(String::from);
    let result = command(&program.to_string_lossy(), &args, false, stop, &|_| {}).await;
    let content = std::fs::read_to_string(&part).map_err(|e| error(&part, &e));
    let _ = std::fs::remove_file(&part);
    result.and(content)
}

fn set_up_zshrc(home: &Path) -> Result<Option<PathBuf>, String> {
    // Otherwise every new terminal would start with an error.
    let state = State::read_from(home.into());
    let starship = find_tool("starship");
    if !state.oh_my_zsh || state.plugins.len() != EXTRA_PLUGINS.len() {
        return Err("Not changed, because Oh My Zsh or a plugin is missing.".into());
    }
    if starship.is_none() && state.starship.is_none() {
        return Err("Not changed, because Starship is missing.".into());
    }
    let path = zshrc(home);
    let old = match std::fs::read_to_string(&path) {
        Ok(old) => old,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(error(&path, &e)),
    };
    // Not in the search path of a terminal that was opened from the desktop, for example.
    let local = state.starship.is_some() && !Path::new("/usr/bin/starship").exists();
    let new = edit(&old, local);
    if new == old {
        return Ok(None);
    }
    check_syntax(&new)?;
    replace(&path, &new)
}

/// Lets zsh read the text without running it.
fn check_syntax(text: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let Some(zsh) = find_tool("zsh") else {
        return Ok(());
    };
    let mut child = Command::new(zsh)
        .args(["--no-rcs", "--no-exec", "/dev/stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        // Fails if zsh has already given up, which the status tells.
        let _ = stdin.write_all(text.as_bytes());
    }
    if child.wait().map_err(|e| e.to_string())?.success() {
        Ok(())
    } else {
        Err("Not changed, because the result would contain a mistake. \
             Please check your .zshrc."
            .into())
    }
}

/// Writes a file and returns the copy of the old one, if there was one. Follows links,
/// because some people keep these files in another folder.
fn replace(path: &Path, content: &str) -> Result<Option<PathBuf>, String> {
    let real = path.canonicalize().unwrap_or_else(|_| path.into());
    let fail = |e: io::Error| error(&real, &e);
    let mut copy = None;
    let old = std::fs::metadata(&real).ok();
    if old.is_some() {
        if std::fs::read(&real).map_err(fail)? == content.as_bytes() {
            return Ok(None);
        }
        let time = chrono::Local::now().format("%Y-%m-%d-%H%M%S");
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let name = format!("{name}.before-reseed-{time}");
        let mut to = path.with_file_name(&name);
        // There may already be one from the same second.
        for number in 2..10 {
            if to.symlink_metadata().is_err() {
                break;
            }
            to = path.with_file_name(format!("{name}-{number}"));
        }
        let mut target = File::create_new(&to).map_err(|e| error(&to, &e))?;
        io::copy(&mut File::open(&real).map_err(fail)?, &mut target).map_err(|e| error(&to, &e))?;
        if let Some(old) = &old {
            target
                .set_permissions(old.permissions())
                .map_err(|e| error(&to, &e))?;
        }
        copy = Some(to);
    }
    let part = hidden(&real);
    let write = || {
        std::fs::write(&part, content)?;
        if let Some(old) = &old {
            std::fs::set_permissions(&part, old.permissions())?;
        }
        std::fs::rename(&part, &real)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&part);
        fail(e)
    })?;
    Ok(copy)
}

const OH_MY_ZSH_COMMENT: &str = "# Oh My Zsh, added by Reseed";
const THEME_COMMENT: &str = "# Starship draws the prompt";
const STARSHIP_COMMENT: &str = "# Starship prompt, added by Reseed";

/// The line that loads Oh My Zsh.
fn loads(line: &str) -> bool {
    let line = line.trim_start();
    (line.starts_with("source ") || line.starts_with(". ")) && line.contains("oh-my-zsh.sh")
}

fn starts_starship(line: &str) -> bool {
    !line.trim_start().starts_with('#') && line.contains("starship init zsh")
}

/// Adds what is missing to the content of a `.zshrc`. `local`: Starship is in a folder that
/// may not be in the search path.
fn edit(old: &str, local: bool) -> String {
    let code = |line: &str| !line.trim_start().starts_with('#');
    let mut lines: Vec<String> = old.lines().map(Into::into).collect();
    let wanted = format!("plugins=({})", PLUGINS.join(" "));
    match lines.iter().position(|l| loads(l)) {
        Some(end) => match plugins(&lines[..end]) {
            Some((from, to, mut names)) => {
                let missing = PLUGINS.iter().filter(|p| !names.iter().any(|n| n == *p));
                let missing: Vec<String> = missing.map(ToString::to_string).collect();
                if !missing.is_empty() {
                    names.extend(missing);
                    // See PLUGINS.
                    let last = PLUGINS[PLUGINS.len() - 1];
                    names.retain(|n| n != last);
                    names.push(last.into());
                    lines.splice(from..=to, [format!("plugins=({})", names.join(" "))]);
                }
            }
            None => lines.insert(end, wanted),
        },
        None => {
            if !lines.is_empty() {
                lines.push(String::new());
            }
            lines.extend([
                OH_MY_ZSH_COMMENT.into(),
                r#"export ZSH="$HOME/.oh-my-zsh""#.into(),
                THEME_COMMENT.into(),
                r#"ZSH_THEME="""#.into(),
                wanted,
                r#"source "$ZSH/oh-my-zsh.sh""#.into(),
            ]);
        }
    }
    if !lines.iter().any(|l| starts_starship(l)) {
        lines.push(String::new());
        lines.push(STARSHIP_COMMENT.into());
        if local && !lines.iter().any(|l| code(l) && l.contains(".local/bin")) {
            lines.push(r#"export PATH="$HOME/.local/bin:$PATH""#.into());
        }
        lines.push(r#"eval "$(starship init zsh)""#.into());
    }
    let new = lines.join("\n") + "\n";
    // Only the end of the file differs, or nothing at all.
    if new.trim_end() == old.trim_end() {
        old.into()
    } else {
        new
    }
}

/// The last `plugins=(…)`: its first and last line, and the names in it.
fn plugins(lines: &[String]) -> Option<(usize, usize, Vec<String>)> {
    let from = lines
        .iter()
        .rposition(|l| l.trim_start().starts_with("plugins=("))?;
    let mut names = Vec::new();
    for (i, line) in lines.iter().enumerate().skip(from) {
        let line = line.trim_start().trim_start_matches("plugins=(");
        let line = line.split('#').next().unwrap_or_default();
        let (inside, closed) = match line.split_once(')') {
            Some((inside, _)) => (inside, true),
            None => (line, false),
        };
        names.extend(inside.split_whitespace().map(String::from));
        if closed {
            return Some((from, i, names));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::Manager;

    const NEW: &str = r#"# Oh My Zsh, added by Reseed
export ZSH="$HOME/.oh-my-zsh"
# Starship draws the prompt
ZSH_THEME=""
plugins=(git docker docker-compose zsh-autosuggestions zsh-syntax-highlighting)
source "$ZSH/oh-my-zsh.sh"

# Starship prompt, added by Reseed
eval "$(starship init zsh)"
"#;

    #[test]
    fn writes_a_new_zshrc() {
        assert_eq!(edit("", false), NEW);
        assert_eq!(edit(NEW, false), NEW);
        assert_eq!(edit(NEW, true), NEW);
        let local = edit("", true);
        assert!(local.contains("export PATH=\"$HOME/.local/bin:$PATH\"\neval"));
        assert_eq!(edit(&local, true), local);
        assert_eq!(edit("alias a=b", false), format!("alias a=b\n\n{NEW}"));
    }

    #[test]
    fn keeps_what_is_in_a_zshrc() {
        let old = "export ZSH=\"$HOME/.oh-my-zsh\"\nZSH_THEME=\"agnoster\"\n# plugins=(x)\n\
                   plugins=(\n  rust # my favourite\n  zsh-syntax-highlighting\n  git\n)\n\
                   source $ZSH/oh-my-zsh.sh\nalias ll='ls -l'\n";
        let new = edit(old, false);
        let expected = "export ZSH=\"$HOME/.oh-my-zsh\"\nZSH_THEME=\"agnoster\"\n# plugins=(x)\n\
                        plugins=(rust git docker docker-compose zsh-autosuggestions \
                        zsh-syntax-highlighting)\n\
                        source $ZSH/oh-my-zsh.sh\nalias ll='ls -l'\n\n\
                        # Starship prompt, added by Reseed\neval \"$(starship init zsh)\"\n";
        assert_eq!(new, expected);
        assert_eq!(edit(&new, false), new);

        // Complete in another order, without a line break at the end.
        let done = "plugins=(zsh-syntax-highlighting zsh-autosuggestions docker-compose docker git)\n\
                    . ~/.oh-my-zsh/oh-my-zsh.sh\neval \"$(starship init zsh)\"";
        assert_eq!(edit(done, true), done);

        // No list of plugins, and Starship is commented out.
        let new = edit(
            "source $ZSH/oh-my-zsh.sh\n#eval \"$(starship init zsh)\"\n",
            false,
        );
        assert!(new.starts_with("plugins=(git docker "));
        assert!(new.ends_with("\neval \"$(starship init zsh)\"\n"));
    }

    #[test]
    fn finds_the_login_shell() {
        let passwd = "root:x:0:0:root:/root:/bin/bash\nme:x:1000:1000::/home/me:/usr/bin/zsh\n\
                      a;b:x:1001:1::/:/bin/sh\n";
        assert_eq!(login(passwd, 0), Some(("root".into(), false)));
        assert_eq!(login(passwd, 1000), Some(("me".into(), true)));
        assert_eq!(login(passwd, 1001), None);
        assert_eq!(login(passwd, 5), None);
        assert!(others_use_zsh(passwd, 0));
        assert!(!others_use_zsh(passwd, 1000));
    }

    fn file(name: &str) -> Download {
        Download {
            name: name.into(),
            url: format!("https://example.org/{name}"),
            size: 1,
            sha256: "0".repeat(64),
        }
    }

    #[test]
    fn plans_only_what_is_missing() {
        let system = System {
            name: String::new(),
            manager: Some(Manager::Pacman),
        };
        let offers = Offers {
            starship: Ok(file("starship")),
            presets: Ok(vec![]),
            fonts: Ok(vec![file("Hack"), file("Meslo")]),
        };
        let mut state = State {
            home: "/home/me".into(),
            login: Some(("me".into(), false)),
            ..State::default()
        };
        let mut choice = Choice {
            default_shell: true,
            preset: Some("jetpack".into()),
            fonts: ["Hack".into()].into(),
        };
        let steps = plan(&state, Some(&offers), &choice, &system);
        let titles: Vec<&str> = steps.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(
            titles[..8],
            [
                "Install zsh and git and make zsh the default shell",
                "Install Oh My Zsh",
                "Install zsh-autosuggestions",
                "Install zsh-syntax-highlighting",
                "Install Starship",
                "Use the preset Jetpack",
                "Set up .zshrc",
                "Install the font Hack",
            ]
        );
        let first = steps[0].describe();
        assert!(first.contains("/bin/sh -c '/usr/bin/pacman -S --needed --noconfirm zsh git && test -x /usr/bin/zsh && "));
        assert!(first.ends_with("--shell /usr/bin/zsh me'"), "{first}");

        let offline = Offers {
            starship: Err("offline".into()),
            ..offers.clone()
        };
        assert_eq!(problem(&state, &offline), Some("offline"));
        assert!(plan(&state, Some(&offline), &choice, &system).is_empty());

        state.zsh = true;
        state.git = true;
        state.oh_my_zsh = true;
        state.plugins = EXTRA_PLUGINS.map(String::from).into();
        state.starship = Some("/usr/bin/starship".into());
        state.zshrc = true;
        state.fonts = ["Hack".into()].into();
        choice.preset = None;
        // Not needed any more.
        assert_eq!(problem(&state, &offline), None);
        let steps = plan(&state, Some(&offline), &choice, &system);
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].title, "Make zsh the default shell");
        choice.default_shell = false;
        assert!(plan(&state, None, &choice, &system).is_empty());
    }

    #[test]
    fn recognises_installed_fonts() {
        for (file, font) in [
            ("DroidSansMNerdFont-Regular.otf", Some("DroidSansMono")),
            // Version 2
            (
                "Droid Sans Mono Nerd Font Complete.otf",
                Some("DroidSansMono"),
            ),
            ("MesloLGSDZNerdFontMono-Bold.ttf", Some("Meslo")),
            ("UbuntuNerdFont-Bold.ttf", Some("Ubuntu")),
            ("UbuntuMonoNerdFont-Bold.ttf", Some("UbuntuMono")),
            ("UbuntuSansMonoNerdFont-Bold.ttf", Some("UbuntuSans")),
            ("IosevkaTermSlabNerdFont-Bold.ttf", Some("IosevkaTermSlab")),
            ("CaskaydiaCoveNerdFont-Bold.ttf", Some("CascadiaCode")),
            ("M+1NerdFont-Bold.ttf", Some("MPlus")),
            ("Hack-Regular.ttf", None),
            ("MysteryNerdFont-Bold.ttf", None),
            ("HackNerdFont.txt", None),
        ] {
            assert_eq!(font_of(file), font, "{file}");
        }

        let dir = std::env::temp_dir().join(format!("reseed-found-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("a/.new")).unwrap();
        std::fs::write(dir.join("a/HackNerdFont-Bold.ttf"), "").unwrap();
        std::fs::write(dir.join("a/.new/AgaveNerdFont-Bold.ttf"), "").unwrap();
        std::os::unix::fs::symlink(&dir, dir.join("a/circle")).unwrap();
        let mut fonts = HashSet::new();
        find_fonts(&dir, 6, &mut |font, _| {
            fonts.insert(font.to_string());
        });
        assert_eq!(fonts, ["Hack".to_string()].into());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// `RESEED_FONT_FILES`: lines like "Hack/any/folder/HackNerdFont-Bold.ttf".
    #[test]
    #[ignore = "needs a list of font files"]
    fn recognises_all_fonts() {
        let list = std::fs::read_to_string(std::env::var("RESEED_FONT_FILES").unwrap()).unwrap();
        let mut fonts = HashSet::new();
        for line in list.lines() {
            let (font, file) = line.split_once('/').unwrap();
            let file = file.rsplit('/').next().unwrap();
            assert_eq!(font_of(file), Some(font), "{line}");
            fonts.insert(font);
        }
        println!("{} files of {} fonts", list.lines().count(), fonts.len());
    }

    #[test]
    fn names_and_presets() {
        assert_eq!(names("b\n\n a \n-x\n../y\n".lines()), ["a", "b"]);
        assert_eq!(preset_title("gruvbox-rainbow"), "Gruvbox Rainbow");
        assert_eq!(preset_title("pure-preset"), "Pure");
    }

    /// A `tar` archive with fonts, one of which wants to be somewhere else.
    fn archive(path: &Path) {
        let mut tar = tar::Builder::new(liblzma::write::XzEncoder::new(
            File::create(path).unwrap(),
            1,
        ));
        for name in ["A.ttf", "folder/B.OTF", "README.md"] {
            let mut header = tar::Header::new_gnu();
            header.set_size(3);
            header.set_mode(0o4777);
            tar.append_data(&mut header, name, &b"abc"[..]).unwrap();
        }
        let mut header = tar::Header::new_gnu();
        let evil = b"../../evil.ttf";
        header.as_old_mut().name[..evil.len()].copy_from_slice(evil);
        header.set_size(3);
        header.set_cksum();
        tar.append(&header, &b"abc"[..]).unwrap();
        tar.into_inner().unwrap().finish().unwrap();
    }

    #[test]
    fn unpacks_only_fonts_into_their_folder() {
        let dir = std::env::temp_dir().join(format!("reseed-fonts-{}", std::process::id()));
        let target = dir.join("fonts/Hack");
        let file = NewFile::create(&target).unwrap();
        archive(&file.part);
        unpack_fonts(&file, &target, &Stop::default()).unwrap();
        let list = |path: &Path| {
            let files = std::fs::read_dir(path).unwrap();
            let mut names: Vec<String> = files
                .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };
        assert_eq!(list(&target), ["A.ttf", "B.OTF", "evil.ttf"]);
        drop(file);
        assert_eq!(list(&dir.join("fonts")), ["Hack"]);
        assert_eq!(list(&dir), ["fonts"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn replaces_a_linked_file_and_keeps_a_copy() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let dir = std::env::temp_dir().join(format!("reseed-replace-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("dotfiles")).unwrap();
        let (real, link) = (dir.join("dotfiles/zshrc"), dir.join(".zshrc"));
        std::fs::write(&real, "old").unwrap();
        std::fs::set_permissions(&real, PermissionsExt::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink("dotfiles/zshrc", &link).unwrap();
        let copy = replace(&link, "new").unwrap().unwrap();
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "old");
        assert_eq!(copy.parent(), Some(dir.as_path()));
        assert!(link.symlink_metadata().unwrap().is_symlink());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "new");
        for file in [&real, &copy] {
            assert_eq!(file.metadata().unwrap().mode() & 0o777, 0o600);
        }
        assert_eq!(replace(&link, "new"), Ok(None));
        let second = replace(&link, "newer").unwrap().unwrap();
        assert_ne!(second, copy);
        assert_eq!(std::fs::read_to_string(&second).unwrap(), "new");
        assert_eq!(replace(&dir.join("fresh"), "x"), Ok(None));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
