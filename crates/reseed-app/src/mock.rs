//! Made-up programs for the screenshots in `docs/screenshots` (feature `screenshot`).
//! Nothing is read from this computer. `scripts/screenshots.sh` takes all of them.

use std::path::PathBuf;

use iced::Task;
use iced::widget::svg;
use reseed_core::backup::{Backup, Entry, Kind};
use reseed_core::config::Config;
use reseed_core::model::{Origin, Program, Source};
use reseed_core::restore::{Action, AppImageSource, Reason, Scope};
use reseed_core::shell::{Download, Offers, Part, State};
use reseed_core::system::{Manager, System};

use crate::app::{App, Item, Message, Page, Show};
use crate::icons::AppIcon;

const FOLDER: &str = "/home/alex/AppImages";

struct Mock {
    name: &'static str,
    summary: &'static str,
    version: &'static str,
    source: Source,
    colour: &'static str,
    /// Drawn in white on a square of 48 x 48.
    shape: &'static str,
}

const fn mock(
    source: Source,
    name: &'static str,
    summary: &'static str,
    version: &'static str,
    colour: &'static str,
    shape: &'static str,
) -> Mock {
    Mock {
        name,
        summary,
        version,
        source,
        colour,
        shape,
    }
}

#[rustfmt::skip]
const MOCKS: [Mock; 15] = [
    mock(Source::Flatpak, "Acorn Notes", "Write down ideas and lists", "4.2.0", "#b7791f",
        "<path d='M15 11h18v26H15z'/><path d='M19 18h10M19 24h10M19 30h6' stroke='#b7791f' stroke-width='2'/>"),
    mock(Source::Native, "Birch Mail", "Read and send email", "128.5", "#2b6cb0",
        "<path d='M10 15h28v18H10z'/><path d='M10 15l14 11 14-11' fill='none' stroke='#2b6cb0' stroke-width='2.5'/>"),
    mock(Source::AppImage, "Comet Draw", "Vector graphics editor", "1.9.3", "#c05621",
        "<path d='M14 34l3-9 14-14 6 6-14 14z'/>"),
    mock(Source::Flatpak, "Fjord Maps", "Find places and plan routes", "47.1", "#2f855a",
        "<path d='M24 10a10 10 0 0 0-10 10c0 7 10 18 10 18s10-11 10-18a10 10 0 0 0-10-10z'/><circle cx='24' cy='20' r='4' fill='#2f855a'/>"),
    mock(Source::Native, "Harbor Files", "Browse and organise your files", "26.04", "#3182ce",
        "<path d='M10 14h11l3 4h14v17H10z'/>"),
    mock(Source::Flatpak, "Juniper Video", "Play films and video clips", "3.0.21", "#805ad5",
        "<path d='M18 13l17 11-17 11z'/>"),
    mock(Source::Flatpak, "Kite Chat", "Talk to friends and groups", "2.14.0", "#00838f",
        "<path d='M11 13h26v18H23l-7 6v-6h-5z'/>"),
    mock(Source::Native, "Lantern Editor", "Text editor for code and prose", "0.98", "#4a5568",
        "<path d='M19 15l-9 9 9 9M29 15l9 9-9 9' fill='none' stroke='#fff' stroke-width='4'/>"),
    mock(Source::Native, "Marble Calculator", "Calculate with units and fractions", "46.1", "#d69e2e",
        "<path d='M22 12h4v24h-4zM12 22h24v4H12z'/>"),
    mock(Source::AppImage, "Nimbus 3D", "Prepare models for 3D printing", "2.8.1", "#319795",
        "<path d='M24 10l13 7v14l-13 7-13-7V17z'/><path d='M11 17l13 7 13-7M24 24v14' fill='none' stroke='#319795' stroke-width='2'/>"),
    mock(Source::Flatpak, "Pebble Photos", "Sort and retouch pictures", "5.6.2", "#d53f8c",
        "<path d='M10 35l9-14 7 10 4-5 8 9z'/><circle cx='32' cy='16' r='4'/>"),
    mock(Source::Native, "Saffron Browser", "Browse the web", "141.0", "#dd6b20",
        "<circle cx='24' cy='24' r='14'/><path d='M10 24h28M24 10c-9 9-9 19 0 28M24 10c9 9 9 19 0 28' fill='none' stroke='#dd6b20' stroke-width='2'/>"),
    mock(Source::Native, "Timber Music", "Play and collect music", "3.11", "#c53030",
        "<path d='M19 12l16-3v20h-3V16l-10 2v16h-3z'/><circle cx='18' cy='34' r='5'/><circle cx='31' cy='30' r='5'/>"),
    mock(Source::Flatpak, "Willow Calendar", "Appointments and reminders", "48.0", "#5a67d8",
        "<path d='M12 13h24v23H12z'/><path d='M12 19h24' stroke='#5a67d8' stroke-width='3'/><path d='M22 24h9v8h-9z' fill='#5a67d8'/>"),
    mock(Source::Native, "Yarrow Terminal", "Run commands", "1.4.7", "#2d3748",
        "<path d='M12 15l9 9-9 9M24 33h12' fill='none' stroke='#fff' stroke-width='4'/>"),
];

impl Mock {
    fn package(&self) -> String {
        self.name.to_lowercase().replace(' ', "-")
    }

    fn app_id(&self) -> String {
        format!("org.example.{}", self.name.replace(' ', ""))
    }

    fn file(&self) -> String {
        format!("{}-x86_64.AppImage", self.name.replace(' ', "_"))
    }

    fn link(&self) -> String {
        format!("https://example.org/{}", self.file())
    }

    fn homepage(&self) -> Option<String> {
        Some(format!("https://example.org/{}", self.package()))
    }

    fn item(&self) -> Item {
        let origin = match self.source {
            Source::Native => Origin::Native {
                package: self.package(),
                arch: "x86_64".into(),
                repo: Some("fedora".into()),
            },
            Source::Flatpak => Origin::Flatpak {
                app_id: self.app_id(),
                branch: "stable".into(),
                arch: "x86_64".into(),
                remote: "flathub".into(),
                remote_url: Some("https://dl.flathub.org/repo/".into()),
                installation: "system".into(),
            },
            Source::AppImage => Origin::AppImage {
                path: PathBuf::from(FOLDER).join(self.file()),
                size: 84_000_000,
                update_info: Some("gh-releases-zsync|example|example|latest|*.zsync".into()),
            },
        };
        let picture = format!(
            "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 48 48'>\
             <rect width='48' height='48' rx='11' fill='{}'/><g fill='#fff'>{}</g></svg>",
            self.colour, self.shape
        );
        Item {
            program: Program {
                name: self.name.into(),
                summary: self.summary.into(),
                version: self.version.into(),
                is_app: true,
                icon: None,
                homepage: self.homepage(),
                origin,
            },
            icon: Some(AppIcon::Vector(svg::Handle::from_memory(
                picture.into_bytes(),
            ))),
        }
    }

    fn entry(&self) -> Entry {
        let kind = match self.source {
            Source::Native => Kind::Native {
                package: self.package(),
                arch: "amd64".into(),
                repo: Some("trixie".into()),
            },
            Source::Flatpak => Kind::Flatpak {
                app_id: self.app_id(),
                branch: "stable".into(),
                arch: "x86_64".into(),
                remote: "flathub".into(),
                remote_url: Some("https://dl.flathub.org/repo/".into()),
                installation: "system".into(),
            },
            Source::AppImage => Kind::AppImage {
                file_name: self.file(),
                size: 84_000_000,
                sha256: "0".repeat(64),
                update_info: None,
                link: (self.name != "Nimbus 3D").then(|| self.link()),
                included: None,
            },
        };
        Entry {
            name: self.name.into(),
            summary: self.summary.into(),
            version: self.version.into(),
            app: true,
            homepage: self.homepage(),
            kind,
        }
    }

    /// Whether it is installed where the backup is opened. The others are missing there.
    fn stays(&self) -> bool {
        matches!(self.name, "Birch Mail" | "Harbor Files" | "Willow Calendar")
    }

    /// How it can be installed.
    fn action(&self) -> Action {
        match self.name {
            "Lantern Editor" => return Action::Unavailable(Reason::NoMatch),
            "Nimbus 3D" => return Action::Unavailable(Reason::NoSource),
            _ => {}
        }
        match self.source {
            Source::Native => Action::Package(format!("{}.x86_64", self.package())),
            Source::Flatpak => Action::Flatpak {
                scope: Scope::System,
                remote: "flathub".into(),
                reference: format!("app/{}/x86_64/stable", self.app_id()),
                add_flathub: false,
            },
            Source::AppImage => Action::AppImage {
                file_name: self.file(),
                sha256: "0".repeat(64),
                from: AppImageSource::Url(self.link()),
            },
        }
    }
}

pub fn wanted() -> bool {
    std::env::var_os("RESEED_MOCK").is_some()
}

/// An app that has "found" the programs above. The tasks that would look for real ones are
/// dropped, which means that they never run.
pub fn app(new: impl FnOnce(Config) -> (App, Task<Message>)) -> App {
    let (mut app, _) = new(Config {
        restore_folder: Some(FOLDER.into()),
        ..Config::default()
    });
    app.system = System {
        name: "Fedora Linux 45 (Workstation Edition)".into(),
        manager: Some(Manager::Dnf),
    };
    let scene = std::env::var("RESEED_SCENE");
    let restoring = matches!(scene.as_deref(), Ok("restore" | "review"));
    let here = |m: &&Mock| !restoring || m.stays();
    let run = app.run;
    for source in Source::ALL {
        let items = MOCKS.iter().filter(|m| m.source == source).filter(here);
        let _ = app.update(Message::Scanned {
            run,
            source,
            result: Ok(items.map(Mock::item).collect()),
        });
    }
    let native = MOCKS.iter().filter(|m| m.source == Source::Native);
    let packages = native
        .filter(here)
        .map(|m| format!("{}.x86_64", m.package()));
    let _ = app.update(Message::Packages {
        run,
        result: Ok(packages.collect()),
    });
    app
}

/// Opens a backup from another computer. No package manager is asked.
pub fn open_backup(app: &mut App) {
    let programs: Vec<Entry> = MOCKS.iter().map(Mock::entry).collect();
    let backup: Backup = serde_json::from_value(serde_json::json!({
        "format": "reseed-backup",
        "version": 1,
        "created": "2026-12-20T09:30:00Z",
        "system": {"name": "Debian GNU/Linux 13 (trixie)", "manager": "apt", "arch": "x86_64"},
        "programs": programs,
    }))
    .expect("a valid backup");
    let _ = app.update(Message::Loaded(
        "/home/alex/old-laptop.json".into(),
        Ok(backup),
    ));
    let actions = MOCKS.iter().enumerate();
    let actions = actions.filter(|(_, m)| !m.stays());
    let actions = actions.map(|(i, m)| (i, m.action())).collect();
    let _ = app.update(Message::Checked {
        run: app.check_run,
        result: Ok(actions),
    });
    let _ = app.update(Message::Show(Show::All));
}

/// The same computer after the shell setup.
pub fn open_shell_removal(app: &mut App) {
    open_shell(app);
    let _ = app.update(Message::ShellRead(Some(State {
        home: "/home/alex".into(),
        zsh: true,
        git: true,
        login: Some(("alex".into(), true)),
        oh_my_zsh: true,
        plugins: ["zsh-autosuggestions", "zsh-syntax-highlighting"]
            .map(String::from)
            .into(),
        starship: Some("/home/alex/.local/bin/starship".into()),
        zshrc: true,
        prompt: true,
        fonts: ["Hack".into(), "JetBrainsMono".into()].into(),
        own_fonts: [(
            "JetBrainsMono".into(),
            vec!["/home/alex/.local/share/fonts/NerdFonts/JetBrainsMono".into()],
        )]
        .into(),
        ..State::default()
    })));
    let _ = app.update(Message::ShellRemove);
    for part in [Part::Zsh, Part::OhMyZsh, Part::Font("JetBrainsMono".into())] {
        let _ = app.update(Message::ShellPart(part));
    }
}

/// A computer where zsh and Git are the only parts that are already there.
pub fn open_shell(app: &mut App) {
    let _ = app.update(Message::Page(Page::Shell));
    let _ = app.update(Message::ShellRead(Some(State {
        home: "/home/alex".into(),
        zsh: true,
        git: true,
        login: Some(("alex".into(), false)),
        fonts: ["Hack".into()].into(),
        ..State::default()
    })));
    let file = |(name, megabytes): (&str, u64)| Download {
        name: name.into(),
        url: format!("https://example.org/{name}"),
        size: megabytes * 1_000_000,
        sha256: "0".repeat(64),
    };
    let presets = [
        "bracketed-segments",
        "catppuccin-powerline",
        "gruvbox-rainbow",
        "jetpack",
        "nerd-font-symbols",
        "no-empty-icons",
        "no-nerd-font",
        "no-runtime-versions",
        "pastel-powerline",
        "plain-text-symbols",
        "pure-preset",
        "tokyo-night",
    ];
    let fonts = [
        ("0xProto", 2),
        ("CascadiaCode", 4),
        ("FiraCode", 3),
        ("Hack", 3),
        ("Iosevka", 92),
        ("JetBrainsMono", 7),
        ("Meslo", 4),
        ("RobotoMono", 3),
        ("SourceCodePro", 4),
        ("UbuntuMono", 2),
    ];
    let _ = app.update(Message::ShellOffers(Offers {
        starship: Ok(file(("starship", 6))),
        presets: Ok(presets.map(String::from).into()),
        fonts: Ok(fonts.map(file).into()),
    }));
    let _ = app.update(Message::ShellPreset(Some("gruvbox-rainbow".into())));
    let _ = app.update(Message::ShellFont("JetBrainsMono".into()));
}
