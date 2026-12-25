//! Application state and what changes it. Drawing is in [`crate::view`].

use std::path::Path;

use iced::keyboard::{self, Key, key::Named};
use iced::widget::{operation, scrollable};
use iced::{Subscription, Task, Theme, theme::Mode};
use reseed_core::model::{Program, Source};
use reseed_core::scan::{ScanError, scan};
use reseed_core::system::System;

use crate::icons::AppIcon;
use crate::style;

pub const SEARCH: &str = "search";
pub const LIST: &str = "list";

/// One row of the list: the program and its icon, loaded and ready to draw.
#[derive(Debug, Clone)]
pub struct Item {
    pub program: Program,
    pub icon: Option<AppIcon>,
}

#[derive(Debug, Clone)]
pub enum ScanState {
    Running,
    Done(Vec<Item>),
    Failed(ScanError),
}

#[derive(Debug, Clone)]
pub enum Message {
    Scanned {
        run: u32,
        source: Source,
        result: Result<Vec<Item>, ScanError>,
    },
    Rescan,
    Search(String),
    FocusSearch,
    ClearSearch,
    /// `None` shows all sources.
    Filter(Option<Source>),
    AllPackages(bool),
    Scrolled(f32),
    SystemTheme(Mode),
    #[cfg(feature = "screenshot")]
    DevScene,
    #[cfg(feature = "screenshot")]
    DevShot(iced::window::Screenshot),
}

pub struct App {
    pub system: System,
    /// In the order of [`Source::ALL`].
    pub scans: [ScanState; 3],
    /// Number of the current scan, so late results of an older one are ignored.
    run: u32,
    pub query: String,
    pub filter: Option<Source>,
    pub all_packages: bool,
    pub scroll: f32,
    /// What the list shows: scan and item index, sorted by name.
    pub visible: Vec<(usize, usize)>,
    mode: Mode,
}

impl App {
    pub fn new() -> (Self, Task<Message>) {
        let mut app = Self {
            system: System::detect(),
            scans: [const { ScanState::Running }; 3],
            run: 0,
            query: String::new(),
            filter: None,
            all_packages: false,
            scroll: 0.0,
            visible: Vec::new(),
            mode: Mode::None,
        };
        let start = [
            app.rescan(),
            iced::system::theme().map(Message::SystemTheme),
            operation::focus(SEARCH),
            #[cfg(feature = "screenshot")]
            crate::dev::start(),
        ];
        (app, Task::batch(start))
    }

    pub fn theme(&self) -> Theme {
        style::theme(self.mode)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            iced::system::theme_changes().map(Message::SystemTheme),
            keyboard::listen().filter_map(shortcut),
        ])
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Scanned {
                run,
                source,
                result,
            } => {
                if run == self.run {
                    self.scans[index(source)] = match result {
                        Ok(items) => ScanState::Done(items),
                        Err(e) => ScanState::Failed(e),
                    };
                    self.refresh();
                }
                Task::none()
            }
            Message::Rescan if self.scanning() => Task::none(),
            Message::Rescan => self.rescan(),
            Message::Search(query) => {
                self.query = query;
                self.refresh_from_top()
            }
            Message::FocusSearch => {
                Task::batch([operation::focus(SEARCH), operation::select_all(SEARCH)])
            }
            Message::ClearSearch => {
                self.query.clear();
                self.refresh_from_top()
            }
            Message::Filter(source) => {
                self.filter = source;
                self.refresh_from_top()
            }
            Message::AllPackages(all) => {
                self.all_packages = all;
                self.refresh_from_top()
            }
            Message::Scrolled(offset) => {
                self.scroll = offset;
                Task::none()
            }
            Message::SystemTheme(mode) => {
                self.mode = mode;
                Task::none()
            }
            #[cfg(feature = "screenshot")]
            Message::DevScene => crate::dev::scene(self),
            #[cfg(feature = "screenshot")]
            Message::DevShot(shot) => crate::dev::save(&shot),
        }
    }

    fn rescan(&mut self) -> Task<Message> {
        self.run += 1;
        self.scans = [const { ScanState::Running }; 3];
        self.refresh();
        // Each source reports on its own, so fast ones show up immediately.
        let run = self.run;
        Task::batch(Source::ALL.map(|source| {
            Task::perform(load(source, self.system.clone()), move |result| {
                Message::Scanned {
                    run,
                    source,
                    result,
                }
            })
        }))
    }

    pub fn scanning(&self) -> bool {
        self.scans.iter().any(|s| matches!(s, ScanState::Running))
    }

    /// How many programs of a source the Apps / All packages switch lets through.
    pub fn count(&self, source: Source) -> Option<usize> {
        match &self.scans[index(source)] {
            ScanState::Done(items) => {
                Some(items.iter().filter(|i| self.in_scope(&i.program)).count())
            }
            _ => None,
        }
    }

    pub fn item(&self, (scan, item): (usize, usize)) -> Option<&Item> {
        match &self.scans[scan] {
            ScanState::Done(items) => items.get(item),
            _ => None,
        }
    }

    fn in_scope(&self, program: &Program) -> bool {
        self.all_packages || program.is_app
    }

    fn refresh_from_top(&mut self) -> Task<Message> {
        self.refresh();
        self.scroll = 0.0;
        operation::scroll_to(LIST, scrollable::AbsoluteOffset { x: 0.0, y: 0.0 })
    }

    fn refresh(&mut self) {
        let mut visible = Vec::new();
        for (s, state) in self.scans.iter().enumerate() {
            let ScanState::Done(items) = state else {
                continue;
            };
            for (i, item) in items.iter().enumerate() {
                let p = &item.program;
                if self.in_scope(p)
                    && self.filter.is_none_or(|f| f == p.source())
                    && p.matches(&self.query)
                {
                    visible.push((p.name.to_lowercase(), (s, i)));
                }
            }
        }
        visible.sort();
        self.visible = visible.into_iter().map(|(_, at)| at).collect();
    }
}

pub fn index(source: Source) -> usize {
    match source {
        Source::Native => 0,
        Source::Flatpak => 1,
        Source::AppImage => 2,
    }
}

async fn load(source: Source, system: System) -> Result<Vec<Item>, ScanError> {
    let programs = scan(source, &system).await?;
    tokio::task::spawn_blocking(move || {
        programs
            .into_iter()
            .map(|program| Item {
                icon: program
                    .icon
                    .as_deref()
                    .and_then(|p: &Path| AppIcon::load(p)),
                program,
            })
            .collect()
    })
    .await
    .map_err(|e| ScanError::Failed(e.to_string()))
}

fn shortcut(event: keyboard::Event) -> Option<Message> {
    let keyboard::Event::KeyPressed { key, modifiers, .. } = event else {
        return None;
    };
    match key.as_ref() {
        Key::Named(Named::Escape) => Some(Message::ClearSearch),
        Key::Named(Named::F5) => Some(Message::Rescan),
        Key::Character("f") if modifiers.command() => Some(Message::FocusSearch),
        Key::Character("r") if modifiers.command() => Some(Message::Rescan),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reseed_core::model::Origin;

    fn item(name: &str, is_app: bool, origin: Origin) -> Item {
        Item {
            program: Program {
                name: name.into(),
                summary: String::new(),
                version: String::new(),
                is_app,
                icon: None,
                origin,
            },
            icon: None,
        }
    }

    fn native(name: &str, is_app: bool) -> Item {
        let origin = Origin::Native {
            package: name.to_lowercase(),
            arch: "x86_64".into(),
            repo: None,
        };
        item(name, is_app, origin)
    }

    fn flatpak(name: &str) -> Item {
        let origin = Origin::Flatpak {
            app_id: format!("org.{name}"),
            branch: "stable".into(),
            arch: "x86_64".into(),
            remote: "flathub".into(),
            installation: "user".into(),
        };
        item(name, true, origin)
    }

    fn app() -> App {
        let (mut app, _) = App::new();
        let run = app.run;
        for (source, items) in [
            (
                Source::Native,
                vec![native("bash", false), native("Zed", true)],
            ),
            (Source::Flatpak, vec![flatpak("gimp")]),
            (Source::AppImage, vec![]),
        ] {
            let _ = app.update(Message::Scanned {
                run,
                source,
                result: Ok(items),
            });
        }
        app
    }

    fn names(app: &App) -> Vec<&str> {
        app.visible
            .iter()
            .filter_map(|at| app.item(*at))
            .map(|i| i.program.name.as_str())
            .collect()
    }

    #[test]
    fn filters_and_sorts_across_sources() {
        let mut app = app();
        assert!(!app.scanning());
        assert_eq!(names(&app), ["gimp", "Zed"]);
        let _ = app.update(Message::AllPackages(true));
        assert_eq!(names(&app), ["bash", "gimp", "Zed"]);
        assert_eq!(app.count(Source::Native), Some(2));
        let _ = app.update(Message::Filter(Some(Source::Native)));
        assert_eq!(names(&app), ["bash", "Zed"]);
        let _ = app.update(Message::Search("ze".into()));
        assert_eq!(names(&app), ["Zed"]);
        let _ = app.update(Message::ClearSearch);
        assert_eq!(names(&app), ["bash", "Zed"]);
    }

    #[test]
    fn ignores_results_of_an_older_scan() {
        let mut app = app();
        let _ = app.update(Message::Rescan);
        let _ = app.update(Message::Scanned {
            run: app.run - 1,
            source: Source::Native,
            result: Ok(vec![native("Old", true)]),
        });
        assert!(app.visible.is_empty());
        assert!(app.scanning());
    }
}
