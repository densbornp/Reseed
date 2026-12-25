//! Dev tool (feature `screenshot`): render the window, save a PNG, exit.
//!
//! ```text
//! RESEED_SCREENSHOT=shot.png RESEED_SCENE=all cargo run --features screenshot
//! ```
//! Scenes: `main` (default), `all` (all packages, scrolled down), `appimage`, `search`,
//! `dialog`, `save` and `restore`. `save` writes the backup `RESEED_FILE` with AppImage files,
//! `restore` opens it, `settings`, `update` pretends there is a new version, `find` also searches a replacement, `review` also plans the installation
//! and `install` REALLY INSTALLS its missing programs.
//! `shell` opens the shell setup, `shell-end` its lower part and `shell-review` its steps.
//! `shell-remove` and `shell-remove-review` do the same for removing, with `RESEED_MOCK`.
//! `RESEED_THEME=light|dark` overrides the system theme.
//! `RESEED_MOCK=1` shows made-up programs instead of the installed ones, see `mock.rs`. Of the
//! scenes with a backup, only `restore` and `review` work with it.

use std::time::Duration;

use iced::widget::{operation, scrollable};
use iced::{Task, theme::Mode};
use reseed_core::model::Source;

use crate::app::{App, LIST, Message, SHELL};
use crate::mock;

pub fn start() -> Task<Message> {
    if std::env::var_os("RESEED_SCREENSHOT").is_none() {
        return Task::none();
    }
    // Long enough for the scan to finish.
    let seconds = if mock::wanted() { 1 } else { 5 };
    Task::perform(tokio::time::sleep(Duration::from_secs(seconds)), |()| {
        Message::DevScene
    })
}

pub fn scene(app: &mut App) -> Task<Message> {
    match std::env::var("RESEED_THEME").as_deref() {
        Ok("dark") => drop(app.update(Message::SystemTheme(Mode::Dark))),
        Ok("light") => drop(app.update(Message::SystemTheme(Mode::Light))),
        _ => {}
    }
    let setup = match std::env::var("RESEED_SCENE").as_deref() {
        Ok(scene @ ("restore" | "review")) if mock::wanted() => {
            mock::open_backup(app);
            if scene == "review" {
                let _ = app.update(Message::Review);
            }
            Task::none()
        }
        Ok("all") => Task::batch([
            app.update(Message::AllPackages(true)),
            operation::scroll_to(LIST, scrollable::AbsoluteOffset { x: 0.0, y: 9000.0 }),
        ]),
        Ok("appimage") => app.update(Message::Filter(Some(Source::AppImage))),
        Ok("dialog") => app.update(Message::NewBackup),
        Ok("save") => {
            let _ = app.update(Message::NewBackup);
            let _ = app.update(Message::IncludeFiles(true));
            app.update(Message::Save(file()))
        }
        Ok(scene @ ("shell" | "shell-end" | "shell-review")) => {
            let open = if mock::wanted() {
                mock::open_shell(app);
                Task::none()
            } else {
                app.update(Message::Page(crate::app::Page::Shell))
            };
            match scene {
                "shell-review" => app.update(Message::ShellReview),
                "shell-end" => {
                    // Real lists have to be loaded first.
                    let seconds = if mock::wanted() { 0 } else { 5 };
                    let wait = tokio::time::sleep(Duration::from_secs(seconds));
                    let end = Task::perform(wait, |()| Message::Nothing)
                        .chain(operation::snap_to_end(SHELL));
                    Task::batch([open, end])
                }
                _ => open,
            }
        }
        Ok(scene @ ("shell-remove" | "shell-remove-review")) if mock::wanted() => {
            mock::open_shell_removal(app);
            if scene == "shell-remove-review" {
                let _ = app.update(Message::ShellRemoveReview);
            }
            Task::none()
        }
        Ok("restore") => app.update(Message::Open(file())),
        Ok("find") => {
            let find = Task::perform(tokio::time::sleep(Duration::from_secs(4)), |()| {
                Message::Find(0)
            });
            Task::batch([app.update(Message::Open(file())), find])
        }
        Ok(scene @ ("review" | "install")) => {
            let later = |seconds, message| {
                Task::perform(
                    tokio::time::sleep(Duration::from_secs(seconds)),
                    move |()| message,
                )
            };
            let install = if scene == "install" {
                later(5, Message::Install)
            } else {
                Task::none()
            };
            Task::batch([
                app.update(Message::Open(file())),
                later(4, Message::Review),
                install,
            ])
        }
        Ok("settings") => {
            app.config.appimage_folders = vec!["/mnt/games/AppImages".into()];
            app.update(Message::Page(crate::app::Page::Settings))
        }
        Ok("update") => {
            let _ = app.update(Message::UpdateChecked(Ok(Some(
                reseed_core::update::Update {
                    version: "9.0.0".into(),
                    kind: Some(reseed_core::update::Kind::Package(
                        reseed_core::system::Manager::Dnf,
                    )),
                    // The real changelog, without its introduction.
                    notes: include_str!("../../../CHANGELOG.md")
                        .split("\n## ")
                        .skip(1)
                        .filter_map(|part| part.split_once('\n'))
                        .map(|(title, text)| reseed_core::update::Notes {
                            version: title.split(' ').next().unwrap_or_default().into(),
                            text: text.trim().into(),
                        })
                        .collect(),
                },
            ))));
            let _ = app.update(Message::Page(crate::app::Page::Settings));
            app.update(Message::GetUpdate)
        }
        Ok("search") => app.update(Message::Search("video".into())),
        _ => Task::none(),
    };
    // Seconds until the screenshot, for scenes that take longer.
    let wait = std::env::var("RESEED_WAIT")
        .ok()
        .and_then(|w| w.parse().ok());
    let wait = wait.unwrap_or(1);
    let shot = Task::perform(tokio::time::sleep(Duration::from_secs(wait)), |()| ())
        .then(|()| iced::window::latest())
        .and_then(iced::window::screenshot)
        .map(Message::DevShot);
    Task::batch([setup, shot])
}

fn file() -> Option<std::path::PathBuf> {
    std::env::var_os("RESEED_FILE").map(Into::into)
}

pub fn save(shot: &iced::window::Screenshot) {
    let path = std::env::var("RESEED_SCREENSHOT").unwrap_or_default();
    let size = shot.size;
    match image::save_buffer(
        &path,
        &shot.rgba,
        size.width,
        size.height,
        image::ColorType::Rgba8,
    ) {
        Ok(()) => println!("saved {path}"),
        Err(e) => eprintln!("{path}: {e}"),
    }
}
