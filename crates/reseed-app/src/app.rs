//! Application state and what changes it. Drawing is in [`crate::view`].

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use iced::futures::channel::mpsc;
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{markdown, operation, scrollable};
use iced::{Subscription, Task, Theme, theme::Mode};
use reseed_core::backup::{self, Backup, BackupError, Entry, Progress, Request};
use reseed_core::compare::{Installed, same_kind};
use reseed_core::config::{Config, ThemeChoice};
use reseed_core::install::{self, Event, Stop};
use reseed_core::manager::Found;
use reseed_core::model::{Origin, Program, Source};
use reseed_core::restore::{self, Action, Step, Work};
use reseed_core::scan::{ScanError, installed_packages, scan};
use reseed_core::shell::{self, Choice, Offers, Part, State as ShellState};
use reseed_core::system::System;
use reseed_core::update::{self, Update};

use crate::icons::AppIcon;
use crate::style;

pub const SEARCH: &str = "search";
pub const LIST: &str = "list";
pub const FIND: &str = "find";
pub const SHELL: &str = "shell";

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Installed,
    Restore,
    Shell,
    Settings,
}

/// Which entries of an opened backup are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Show {
    All,
    Missing,
    Installed,
}

/// What a list of steps is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    /// Installs from a backup.
    Restore,
    ShellSetup,
    ShellRemoval,
}

/// What covers the window.
pub enum Dialog {
    /// Choosing which parts of the shell setup to remove.
    ShellRemoval,
    /// Options for a new backup.
    Options {
        include_files: bool,
        /// AppImages without a download source: path, name and the link typed so far.
        links: Vec<(PathBuf, String, String)>,
    },
    Saving(Arc<Progress>),
    /// What would be done to install the chosen entries.
    Review {
        steps: Vec<Step>,
        chosen: Vec<usize>,
        job: Job,
    },
    Installing(Install),
    /// Searching a package to install instead of a missing one.
    Find(Find),
    /// Updating Reseed itself.
    Update(Updating),
}

pub struct Updating {
    pub update: Update,
    /// Changes by version, ready to draw.
    pub notes: Vec<(String, markdown::Content)>,
    pub state: UpdateState,
}

pub enum UpdateState {
    /// Waits for the user to agree.
    Ready,
    /// Progress of the download. At 1 it is being installed and can't be stopped.
    Running(f32, Stop),
    Done,
    Failed(String),
}

pub struct Find {
    /// Index of the entry to replace.
    pub entry: usize,
    pub query: String,
    pub results: Results,
}

pub enum Results {
    Searching,
    Done(Vec<Found>),
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepState {
    Waiting,
    Running,
    Done,
    Failed(String),
}

/// A running or finished installation.
pub struct Install {
    pub steps: Vec<(Step, StepState)>,
    /// Entries of the backup that should be installed.
    chosen: Vec<usize>,
    pub log: VecDeque<String>,
    /// Of the current download.
    pub fraction: f32,
    pub stop: Stop,
    pub finished: bool,
    pub job: Job,
}

/// The page that sets up the shell.
pub struct Shell {
    /// `None` until known.
    pub state: Option<ShellState>,
    /// `None` until known.
    pub offers: Option<Offers>,
    pub choice: Choice,
    /// Chosen in [`Dialog::ShellRemoval`].
    pub remove: HashSet<Part>,
    /// Search text for fonts.
    pub query: String,
}

/// Whether it is known what can be installed from the opened backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    Waiting,
    Running,
    Done(HashMap<usize, Action>),
    Failed(String),
}

pub struct Notice {
    pub ok: bool,
    pub text: String,
}

/// A backup that was opened for restoring.
pub struct Opened {
    pub path: PathBuf,
    pub backup: Backup,
    /// Per entry; `None` if unknown, e.g. while still scanning.
    pub installed: Vec<Option<bool>>,
    pub check: Check,
    /// Entries that can be installed but shouldn't be.
    unticked: HashSet<usize>,
    /// Packages the user picked instead of the original ones.
    replacements: HashMap<usize, (Found, Action)>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Packages {
        run: u32,
        result: Result<HashSet<String>, ScanError>,
    },
    Page(Page),
    Toggle(String),
    /// Ticks or unticks everything the list shows.
    ToggleShown(bool),
    NewBackup,
    IncludeFiles(bool),
    Link(usize, String),
    CloseDialog,
    ChooseTarget,
    Save(Option<PathBuf>),
    Saved(PathBuf, usize, Result<(), BackupError>),
    /// The user closes the window.
    Quit,
    /// Redraws the progress bar.
    Tick,
    ChooseBackup,
    Open(Option<PathBuf>),
    Loaded(PathBuf, Result<Backup, BackupError>),
    Show(Show),
    Checked {
        run: u32,
        result: Result<HashMap<usize, Action>, ScanError>,
    },
    ToggleEntry(usize),
    ToggleShownEntries(bool),
    /// Opens the search for a replacement of an entry.
    Find(usize),
    FindInput(String),
    FindNow,
    FindDone {
        run: u32,
        result: Result<Vec<Found>, ScanError>,
    },
    Replace(Found),
    /// Goes back to the original package.
    KeepOriginal,
    Review,
    Install,
    Installing(Event),
    InstallFinished,
    /// Plans the entries that are still missing again.
    Retry,
    CloseNotice,
    Theme(ThemeChoice),
    AddFolder,
    FolderAdded(Option<PathBuf>),
    RemoveFolder(usize),
    ChooseRestoreFolder,
    /// `None` goes back to the usual folder.
    RestoreFolder(Option<PathBuf>),
    MenuEntries(bool),
    UpdateCheck(bool),
    UpdateChecked(Result<Option<Update>, String>),
    /// Shows what is new and offers to install it.
    GetUpdate,
    InstallUpdate,
    UpdateProgress(f32),
    UpdateFinished(Result<(), String>),
    /// Closes this version and starts the new one.
    Restart,
    ShellRead(Option<ShellState>),
    ShellOffers(Offers),
    /// Looks again at what is installed and available.
    ShellReload,
    ShellDefault(bool),
    /// `None` keeps the prompt as it is.
    ShellPreset(Option<String>),
    ShellFont(String),
    ShellSearch(String),
    ShellReview,
    /// Asks what to remove.
    ShellRemove,
    ShellPart(Part),
    ShellRemoveReview,
    /// Opens a web page in the browser.
    Browse(String),
    /// The same for a link in the description of a new version.
    NotesLink(String),
    Browsed(String, bool),
    /// The folder dialog was closed without a choice.
    Nothing,
    Escape,
    Scanned {
        run: u32,
        source: Source,
        result: Result<Vec<Item>, ScanError>,
    },
    Rescan,
    Search(String),
    FocusSearch,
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
    /// Number of the current scan or check, so late results of older ones are ignored.
    pub run: u32,
    pub query: String,
    pub filter: Option<Source>,
    pub all_packages: bool,
    pub scroll: f32,
    pub page: Page,
    /// Keys of the ticked programs.
    selected: HashSet<String>,
    /// Keys of all programs seen so far. New ones are ticked if they are apps.
    known: HashSet<String>,
    /// All installed system packages; `None` until known.
    packages: Option<HashSet<String>>,
    /// The list of system packages has arrived or failed.
    packages_done: bool,
    pub check_run: u32,
    find_run: u32,
    /// Icons of installed programs by technical name, for entries of a backup.
    pub icons: HashMap<String, AppIcon>,
    pub dialog: Option<Dialog>,
    pub notice: Option<Notice>,
    pub opened: Option<Opened>,
    pub show: Show,
    /// Indexes of the backup entries the list shows.
    pub visible_entries: Vec<usize>,
    /// A newer version of Reseed.
    pub update: Option<Update>,
    pub shell: Shell,
    pub config: Config,
    /// Off in tests, which must not touch the settings of the user.
    persist: bool,
    quitting: bool,
    /// What the list shows: scan and item index, sorted by name.
    pub visible: Vec<(usize, usize)>,
    mode: Mode,
}

impl App {
    pub fn new() -> (Self, Task<Message>) {
        #[cfg(feature = "screenshot")]
        if crate::mock::wanted() {
            let app = crate::mock::app(|config| Self::with_config(config, false));
            return (app, crate::dev::start());
        }
        Self::with_config(Config::load(), true)
    }

    fn with_config(config: Config, persist: bool) -> (Self, Task<Message>) {
        let mut app = Self {
            system: System::detect(),
            scans: [const { ScanState::Running }; 3],
            run: 0,
            query: String::new(),
            filter: None,
            all_packages: false,
            scroll: 0.0,
            page: Page::Installed,
            selected: HashSet::new(),
            known: HashSet::new(),
            packages: None,
            packages_done: false,
            check_run: 0,
            find_run: 0,
            icons: HashMap::new(),
            dialog: None,
            notice: None,
            opened: None,
            show: Show::Missing,
            visible_entries: Vec::new(),
            update: None,
            shell: Shell {
                state: None,
                offers: None,
                choice: Choice {
                    default_shell: true,
                    ..Choice::default()
                },
                remove: HashSet::new(),
                query: String::new(),
            },
            config,
            persist,
            quitting: false,
            visible: Vec::new(),
            mode: Mode::None,
        };
        let start = [
            app.rescan(),
            app.check_update(),
            iced::system::theme().map(Message::SystemTheme),
            operation::focus(SEARCH),
            #[cfg(feature = "screenshot")]
            crate::dev::start(),
        ];
        (app, Task::batch(start))
    }

    pub fn theme(&self) -> Theme {
        style::theme(match self.config.theme {
            ThemeChoice::System => self.mode,
            ThemeChoice::Light => Mode::Light,
            ThemeChoice::Dark => Mode::Dark,
        })
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let redraw = match self.dialog {
            Some(Dialog::Saving(_)) => {
                iced::time::every(Duration::from_millis(100)).map(|_| Message::Tick)
            }
            _ => Subscription::none(),
        };
        Subscription::batch([
            iced::system::theme_changes().map(Message::SystemTheme),
            keyboard::listen().filter_map(shortcut),
            redraw,
            iced::window::close_requests().map(|_| Message::Quit),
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
                    if let Ok(items) = &result {
                        self.learn(items);
                    }
                    self.scans[index(source)] = match result {
                        Ok(items) => ScanState::Done(items),
                        Err(e) => ScanState::Failed(e),
                    };
                    self.refresh();
                }
                self.check_backup()
            }
            Message::Packages { run, result } => {
                if run == self.run {
                    // The scan of the same source already shows why it failed.
                    self.packages = result.ok();
                    self.packages_done = true;
                    self.refresh();
                }
                self.check_backup()
            }
            // Shortcuts must not act on what a dialog covers.
            Message::Rescan
            | Message::FocusSearch
            | Message::NewBackup
            | Message::ChooseBackup
            | Message::Page(_)
                if self.dialog.is_some() =>
            {
                Task::none()
            }
            Message::Page(page) => {
                self.page = page;
                self.notice = None;
                let top = self.refresh_from_top();
                if page == Page::Shell {
                    Task::batch([top, self.read_shell()])
                } else {
                    top
                }
            }
            Message::Toggle(key) => {
                if !self.selected.remove(&key) {
                    self.selected.insert(key);
                }
                Task::none()
            }
            Message::ToggleShown(on) => {
                let keys: Vec<String> = self.shown().map(|i| i.program.key()).collect();
                for key in keys {
                    if on {
                        self.selected.insert(key);
                    } else {
                        self.selected.remove(&key);
                    }
                }
                Task::none()
            }
            Message::NewBackup => {
                if self.page == Page::Installed && !self.scanning() && self.selected_count() > 0 {
                    self.dialog = Some(self.backup_options());
                }
                Task::none()
            }
            Message::IncludeFiles(on) => {
                if let Some(Dialog::Options { include_files, .. }) = &mut self.dialog {
                    *include_files = on;
                }
                Task::none()
            }
            Message::Link(i, text) => {
                if let Some(Dialog::Options { links, .. }) = &mut self.dialog
                    && let Some((.., link)) = links.get_mut(i)
                {
                    *link = text;
                }
                Task::none()
            }
            Message::CloseDialog => {
                match &self.dialog {
                    // Closes by itself once the unfinished file is cleaned up.
                    Some(Dialog::Saving(progress)) => progress.cancel(),
                    Some(Dialog::Installing(install)) if !install.finished => {
                        install.stop.request();
                    }
                    Some(Dialog::Update(Updating {
                        state: UpdateState::Running(_, stop),
                        ..
                    })) => stop.request(),
                    _ => self.dialog = None,
                }
                Task::none()
            }
            Message::ChooseTarget => match &self.dialog {
                Some(Dialog::Options { include_files, .. }) if self.links_valid() => {
                    Task::perform(choose_target(*include_files), Message::Save)
                }
                _ => Task::none(),
            },
            Message::Save(path) => path.map_or_else(Task::none, |path| self.save(path)),
            Message::Quit => {
                // Leave once unfinished work is stopped and cleaned up.
                match &self.dialog {
                    Some(Dialog::Saving(progress)) => progress.cancel(),
                    Some(Dialog::Installing(install)) if !install.finished => {
                        install.stop.request();
                    }
                    Some(Dialog::Update(Updating {
                        state: UpdateState::Running(_, stop),
                        ..
                    })) => stop.request(),
                    _ => return iced::exit(),
                }
                self.quitting = true;
                Task::none()
            }
            Message::Saved(..) if self.quitting => iced::exit(),
            Message::Saved(path, count, result) => {
                self.dialog = None;
                self.notice = match result {
                    Ok(()) => Some(Notice {
                        ok: true,
                        text: format!("Saved {count} programs to {}", path.display()),
                    }),
                    Err(BackupError::Cancelled) => None,
                    Err(e) => Some(Notice {
                        ok: false,
                        text: e.to_string(),
                    }),
                };
                Task::none()
            }
            Message::Tick => Task::none(),
            Message::ChooseBackup => Task::perform(choose_backup(), Message::Open),
            Message::Open(path) => path.map_or_else(Task::none, |path| {
                let from = path.clone();
                Task::perform(blocking(move || backup::load(&from)), move |result| {
                    Message::Loaded(path.clone(), result)
                })
            }),
            Message::Loaded(path, result) => {
                self.page = Page::Restore;
                match result {
                    Ok(backup) => {
                        self.notice = None;
                        self.show = Show::Missing;
                        self.query.clear();
                        self.filter = None;
                        self.opened = Some(Opened {
                            path,
                            installed: Vec::new(),
                            check: Check::Waiting,
                            unticked: HashSet::new(),
                            replacements: HashMap::new(),
                            backup,
                        });
                    }
                    // A backup that is already open stays open.
                    Err(e) => {
                        self.notice = Some(Notice {
                            ok: false,
                            text: e.to_string(),
                        });
                    }
                }
                Task::batch([self.refresh_from_top(), self.check_backup()])
            }
            Message::Checked { run, result } => {
                if run == self.check_run
                    && let Some(opened) = &mut self.opened
                {
                    opened.check = match result {
                        Ok(actions) => Check::Done(actions),
                        Err(e) => Check::Failed(e.to_string()),
                    };
                }
                Task::none()
            }
            Message::ToggleEntry(i) => {
                if let Some(opened) = &mut self.opened
                    && !opened.unticked.remove(&i)
                {
                    opened.unticked.insert(i);
                }
                Task::none()
            }
            Message::ToggleShownEntries(on) => {
                let shown: Vec<usize> = self.shown_installable().collect();
                if let Some(opened) = &mut self.opened {
                    for i in shown {
                        if on {
                            opened.unticked.remove(&i);
                        } else {
                            opened.unticked.insert(i);
                        }
                    }
                }
                Task::none()
            }
            Message::Find(i) => {
                let Some((entry, _)) = self.entry(i).filter(|_| self.replaceable(i)) else {
                    return Task::none();
                };
                // Distributions split programs differently, so the name people use finds
                // more than the name of the package.
                let query = if entry.app {
                    entry.name.to_lowercase()
                } else {
                    entry.technical_name().to_string()
                };
                self.dialog = Some(Dialog::Find(Find {
                    entry: i,
                    query,
                    results: Results::Searching,
                }));
                Task::batch([self.find(), operation::focus(FIND)])
            }
            Message::FindInput(text) => {
                if let Some(Dialog::Find(find)) = &mut self.dialog {
                    find.query = text;
                }
                Task::none()
            }
            Message::FindNow => self.find(),
            Message::FindDone { run, result } => {
                if run == self.find_run
                    && let Some(Dialog::Find(find)) = &mut self.dialog
                {
                    find.results = match result {
                        Ok(found) => Results::Done(found),
                        Err(e) => Results::Failed(e.to_string()),
                    };
                }
                Task::none()
            }
            Message::Replace(found) => {
                if let (Some(Dialog::Find(find)), Some(opened), Some(manager)) =
                    (&self.dialog, &mut self.opened, self.system.manager)
                {
                    let action = restore::replacement(&found, manager);
                    opened.replacements.insert(find.entry, (found, action));
                    opened.unticked.remove(&find.entry);
                    self.dialog = None;
                    self.refresh();
                }
                Task::none()
            }
            Message::KeepOriginal => {
                if let (Some(Dialog::Find(find)), Some(opened)) = (&self.dialog, &mut self.opened) {
                    opened.replacements.remove(&find.entry);
                    self.dialog = None;
                    self.refresh();
                }
                Task::none()
            }
            Message::Review if self.dialog.is_none() => {
                self.review(self.chosen());
                Task::none()
            }
            Message::Review => Task::none(),
            Message::Retry => {
                match &self.dialog {
                    Some(Dialog::Installing(i)) if i.job != Job::Restore => {
                        self.review_shell(i.job);
                    }
                    _ => self.review(self.still_missing()),
                }
                Task::none()
            }
            Message::Install => self.install(),
            Message::Installing(event) => {
                if let Some(Dialog::Installing(install)) = &mut self.dialog {
                    install.apply(event);
                }
                Task::none()
            }
            Message::InstallFinished if self.quitting => iced::exit(),
            Message::InstallFinished => {
                let mut shell = Task::none();
                if let Some(Dialog::Installing(install)) = &mut self.dialog {
                    install.finished = true;
                    if install.job != Job::Restore {
                        // Chosen fonts are cleared once they are found.
                        let preset = |(step, state): &(Step, StepState)| {
                            matches!(step.work, Work::Shell(shell::Task::Preset { .. }))
                                && *state == StepState::Done
                        };
                        if install.steps.iter().any(preset) {
                            self.shell.choice.preset = None;
                        }
                        if install.job == Job::ShellRemoval {
                            // Starship may have to be downloaded again.
                            self.shell.offers = None;
                        }
                        self.shell.state = None;
                        shell = self.read_shell();
                    }
                }
                // Only what is really there afterwards counts as installed.
                Task::batch([shell, self.rescan()])
            }
            Message::Show(show) => {
                self.show = show;
                self.refresh_from_top()
            }
            Message::CloseNotice => {
                self.notice = None;
                Task::none()
            }
            Message::Theme(theme) => {
                self.config.theme = theme;
                self.save_config();
                Task::none()
            }
            Message::AddFolder => {
                Task::perform(choose_folder("Look for AppImages in"), Message::FolderAdded)
            }
            Message::FolderAdded(folder) => {
                let folders = &mut self.config.appimage_folders;
                match folder.filter(|f| !folders.contains(f)) {
                    Some(folder) => {
                        folders.push(folder);
                        self.save_config();
                        self.rescan()
                    }
                    None => Task::none(),
                }
            }
            Message::RemoveFolder(i) => {
                if i < self.config.appimage_folders.len() {
                    self.config.appimage_folders.remove(i);
                    self.save_config();
                    return self.rescan();
                }
                Task::none()
            }
            Message::ChooseRestoreFolder => {
                Task::perform(choose_folder("Put restored AppImages in"), |folder| {
                    folder.map_or(Message::Nothing, |f| Message::RestoreFolder(Some(f)))
                })
            }
            Message::RestoreFolder(folder) => {
                self.config.restore_folder = folder;
                self.save_config();
                self.rescan()
            }
            Message::MenuEntries(on) => {
                self.config.no_menu_entries = !on;
                self.save_config();
                Task::none()
            }
            Message::UpdateCheck(on) => {
                self.config.no_update_check = !on;
                self.update = None;
                self.save_config();
                self.check_update()
            }
            Message::UpdateChecked(result) => {
                match result {
                    // It may have been turned off meanwhile.
                    Ok(update) if !self.config.no_update_check => self.update = update,
                    Ok(_) => {}
                    // Being offline is normal and nothing to bother the user with.
                    Err(e) => eprintln!("could not look for a new version: {e}"),
                }
                Task::none()
            }
            Message::GetUpdate => {
                let Some(update) = self.update.clone().filter(|_| self.dialog.is_none()) else {
                    return Task::none();
                };
                let notes = update.notes.iter().filter(|n| !n.text.is_empty());
                let notes = notes.map(|n| (n.version.clone(), markdown::Content::parse(&n.text)));
                self.dialog = Some(Dialog::Update(Updating {
                    notes: notes.collect(),
                    update,
                    state: UpdateState::Ready,
                }));
                Task::none()
            }
            Message::InstallUpdate => self.install_update(),
            Message::UpdateProgress(fraction) => {
                if let Some(Dialog::Update(updating)) = &mut self.dialog
                    && let UpdateState::Running(progress, _) = &mut updating.state
                {
                    *progress = fraction;
                }
                Task::none()
            }
            Message::UpdateFinished(_) if self.quitting => iced::exit(),
            Message::UpdateFinished(result) => {
                let Some(Dialog::Update(updating)) = &mut self.dialog else {
                    return Task::none();
                };
                let stopped =
                    matches!(&updating.state, UpdateState::Running(_, s) if s.is_requested());
                match result {
                    Ok(()) => {
                        updating.state = UpdateState::Done;
                        self.update = None;
                    }
                    Err(_) if stopped => self.dialog = None,
                    Err(e) => updating.state = UpdateState::Failed(e),
                }
                Task::none()
            }
            Message::Restart => {
                let Some(Dialog::Update(updating)) = &mut self.dialog else {
                    return Task::none();
                };
                let Some(kind) = &updating.update.kind else {
                    return Task::none();
                };
                match update::restart(kind) {
                    Ok(()) => iced::exit(),
                    Err(e) => {
                        updating.state = UpdateState::Failed(e);
                        Task::none()
                    }
                }
            }
            Message::ShellRead(state) => {
                self.shell.state = state;
                let Some(state) = &self.shell.state else {
                    return Task::none();
                };
                self.shell.choice.fonts.retain(|f| !state.fonts.contains(f));
                let left = shell::removable(state, &self.system);
                let left = |part: &Part| left.iter().any(|(p, _)| p == part);
                self.shell.remove.retain(left);
                let complete = |o: &Offers| o.presets.is_ok() && o.fonts.is_ok();
                if self.shell.offers.as_ref().is_some_and(complete) {
                    return Task::none();
                }
                // What was loaded before stays until then.
                Task::perform(shell::offers(state.starship.clone()), Message::ShellOffers)
            }
            Message::ShellOffers(offers) => {
                self.shell.offers = Some(offers);
                Task::none()
            }
            Message::ShellReload => {
                self.shell.state = None;
                self.shell.offers = None;
                self.read_shell()
            }
            Message::ShellDefault(on) => {
                self.shell.choice.default_shell = on;
                Task::none()
            }
            Message::ShellPreset(preset) => {
                self.shell.choice.preset = preset;
                Task::none()
            }
            Message::ShellFont(name) => {
                let fonts = &mut self.shell.choice.fonts;
                if !fonts.remove(&name) {
                    fonts.insert(name);
                }
                Task::none()
            }
            Message::ShellSearch(query) => {
                self.shell.query = query;
                Task::none()
            }
            Message::ShellReview => {
                if self.dialog.is_none() {
                    self.review_shell(Job::ShellSetup);
                }
                Task::none()
            }
            Message::ShellRemove => {
                if self.dialog.is_none() && !self.shell_parts().is_empty() {
                    self.shell.remove.clear();
                    self.dialog = Some(Dialog::ShellRemoval);
                }
                Task::none()
            }
            Message::ShellPart(part) => {
                let chosen = &mut self.shell.remove;
                if !chosen.remove(&part) {
                    chosen.insert(part);
                }
                Task::none()
            }
            Message::ShellRemoveReview => {
                if matches!(self.dialog, Some(Dialog::ShellRemoval)) {
                    self.review_shell(Job::ShellRemoval);
                }
                Task::none()
            }
            // The text comes from the internet.
            Message::NotesLink(url) if !backup::is_link(&url) => Task::none(),
            Message::NotesLink(url) | Message::Browse(url) => {
                let open = url.clone();
                Task::perform(browse(open), move |ok| Message::Browsed(url.clone(), ok))
            }
            Message::Browsed(url, ok) => {
                if !ok {
                    self.notice = Some(Notice {
                        ok: false,
                        text: format!("Your browser could not be opened. The address is {url}"),
                    });
                }
                Task::none()
            }
            Message::Nothing => Task::none(),
            // Too easy to press by accident to stop an installation.
            Message::Escape if self.installing() => Task::none(),
            Message::Escape if self.dialog.is_some() => self.update(Message::CloseDialog),
            Message::Rescan if self.scanning() => Task::none(),
            Message::Rescan => self.rescan(),
            Message::Search(query) => {
                self.query = query;
                self.refresh_from_top()
            }
            Message::FocusSearch => {
                Task::batch([operation::focus(SEARCH), operation::select_all(SEARCH)])
            }
            Message::Escape => {
                self.query.clear();
                self.refresh_from_top()
            }
            Message::Filter(source) => {
                self.filter = source;
                if matches!(self.page, Page::Shell | Page::Settings) {
                    self.page = Page::Installed;
                    self.notice = None;
                }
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
            Message::DevShot(shot) => {
                crate::dev::save(&shot);
                self.update(Message::Quit)
            }
        }
    }

    /// The file is tiny, so this doesn't need a thread of its own.
    fn save_config(&mut self) {
        if !self.persist {
            return;
        }
        if let Err(e) = self.config.save() {
            self.notice = Some(Notice {
                ok: false,
                text: format!("The settings could not be saved: {e}"),
            });
        }
    }

    fn check_update(&self) -> Task<Message> {
        if self.config.no_update_check || !self.persist {
            return Task::none();
        }
        let system = self.system.clone();
        Task::perform(
            async move { update::newer(&system).await },
            Message::UpdateChecked,
        )
    }

    fn install_update(&mut self) -> Task<Message> {
        let Some(Dialog::Update(updating)) = &mut self.dialog else {
            return Task::none();
        };
        let Some(kind) = updating.update.kind.clone() else {
            return Task::none();
        };
        if matches!(updating.state, UpdateState::Running(..) | UpdateState::Done) {
            return Task::none();
        }
        let stop = Stop::default();
        updating.state = UpdateState::Running(0.0, stop.clone());
        let version = updating.update.version.clone();
        let (sender, receiver) = mpsc::unbounded();
        let work = async move {
            // Sending fails only if the app is closing.
            let result = update::install(&version, &kind, &stop, &|fraction| {
                let _ = sender.unbounded_send(Message::UpdateProgress(fraction));
            })
            .await;
            let _ = sender.unbounded_send(Message::UpdateFinished(result));
        };
        Task::batch([Task::future(work).discard(), Task::stream(receiver)])
    }

    fn rescan(&mut self) -> Task<Message> {
        self.run += 1;
        self.scans = [const { ScanState::Running }; 3];
        self.packages = None;
        self.packages_done = false;
        if let Some(opened) = &mut self.opened {
            opened.check = Check::Waiting;
        }
        self.refresh();
        // Each source reports on its own, so fast ones show up immediately.
        let run = self.run;
        let scans = Task::batch(Source::ALL.map(|source| {
            Task::perform(
                load(source, self.system.clone(), self.config.extra_folders()),
                move |result| Message::Scanned {
                    run,
                    source,
                    result,
                },
            )
        }));
        let system = self.system.clone();
        let packages = Task::perform(
            async move { installed_packages(&system).await },
            move |result| Message::Packages { run, result },
        );
        Task::batch([scans, packages])
    }

    /// Ticks apps that weren't there before. What the user ticked or unticked stays.
    fn learn(&mut self, items: &[Item]) {
        for item in items {
            let key = item.program.key();
            if self.known.insert(key.clone()) && item.program.is_app {
                self.selected.insert(key);
            }
            if let Some(icon) = &item.icon {
                self.icons.insert(icon_key(&item.program), icon.clone());
            }
        }
    }

    /// Finds out what can be installed, once it is known what is missing.
    fn check_backup(&mut self) -> Task<Message> {
        let ready = self.packages_done && !self.scanning();
        let Some(opened) = self.opened.as_mut().filter(|_| ready) else {
            return Task::none();
        };
        if opened.check != Check::Waiting {
            return Task::none();
        }
        opened.check = Check::Running;
        self.check_run += 1;
        let run = self.check_run;
        let missing: Vec<usize> = opened
            .installed
            .iter()
            .enumerate()
            .filter(|(_, installed)| **installed == Some(false))
            .map(|(i, _)| i)
            .collect();
        let (backup, system) = (opened.backup.clone(), self.system.clone());
        Task::perform(
            async move { restore::check(&backup, &missing, &system).await },
            move |result| Message::Checked { run, result },
        )
    }

    fn find(&mut self) -> Task<Message> {
        let (Some(Dialog::Find(find)), Some(manager)) = (&mut self.dialog, self.system.manager)
        else {
            return Task::none();
        };
        find.results = Results::Searching;
        self.find_run += 1;
        let run = self.find_run;
        let query = find.query.clone();
        Task::perform(async move { manager.search(&query).await }, move |result| {
            Message::FindDone { run, result }
        })
    }

    /// The missing entry can be installed, and how.
    pub fn action(&self, i: usize) -> Option<&Action> {
        let opened = self.opened.as_ref()?;
        match &opened.check {
            Check::Done(actions) => {
                let replaced = opened.replacements.get(&i).map(|(_, action)| action);
                replaced.or_else(|| actions.get(&i))
            }
            _ => None,
        }
    }

    pub fn replacement(&self, i: usize) -> Option<&Found> {
        Some(&self.opened.as_ref()?.replacements.get(&i)?.0)
    }

    /// The user can search for another package instead.
    pub fn replaceable(&self, i: usize) -> bool {
        let is_package = self
            .entry(i)
            .is_some_and(|(e, installed)| e.source() == Source::Native && installed == Some(false));
        is_package
            && self.system.manager.is_some()
            && (self.replacement(i).is_some()
                || matches!(self.action(i), Some(Action::Unavailable(_))))
    }

    pub fn installable(&self, i: usize) -> bool {
        self.action(i)
            .is_some_and(|a| !matches!(a, Action::Unavailable(_)))
    }

    pub fn is_chosen(&self, i: usize) -> bool {
        let unticked = self
            .opened
            .as_ref()
            .is_some_and(|o| o.unticked.contains(&i));
        self.installable(i) && !unticked
    }

    /// Entries to install, including those hidden by a filter or search.
    pub fn chosen(&self) -> Vec<usize> {
        let count = self.count_entries(None);
        (0..count).filter(|i| self.is_chosen(*i)).collect()
    }

    pub fn shown_installable(&self) -> impl Iterator<Item = usize> {
        let shown = self.visible_entries.iter().copied();
        shown.filter(|i| self.installable(*i))
    }

    fn review(&mut self, chosen: Vec<usize>) {
        let list: Vec<(&str, &Action)> = chosen
            .iter()
            .filter_map(|i| Some((self.entry(*i)?.0.name.as_str(), self.action(*i)?)))
            .collect();
        let steps = restore::plan(
            &list,
            &self.config.restore_folder(),
            !self.config.no_menu_entries,
            self.system.manager,
        );
        if !steps.is_empty() {
            self.dialog = Some(Dialog::Review {
                steps,
                chosen,
                job: Job::Restore,
            });
        }
    }

    fn read_shell(&self) -> Task<Message> {
        let read = async { tokio::task::spawn_blocking(ShellState::read).await };
        Task::perform(read, |state| Message::ShellRead(state.ok().flatten()))
    }

    /// What is left to do for the shell.
    pub fn shell_steps(&self) -> Vec<Step> {
        let Shell {
            state,
            offers,
            choice,
            ..
        } = &self.shell;
        // Without the offers, steps would be left out silently.
        match (state, offers) {
            (Some(state), Some(offers)) => shell::plan(state, Some(offers), choice, &self.system),
            _ => Vec::new(),
        }
    }

    /// What can be removed, and why not if that is the case.
    pub fn shell_parts(&self) -> Vec<(Part, Option<String>)> {
        let state = self.shell.state.as_ref();
        state.map_or_else(Vec::new, |state| shell::removable(state, &self.system))
    }

    pub fn shell_removal(&self) -> Vec<Step> {
        let state = self.shell.state.as_ref();
        state.map_or_else(Vec::new, |state| {
            shell::plan_removal(state, &self.shell.remove, &self.system)
        })
    }

    fn review_shell(&mut self, job: Job) {
        let steps = match job {
            Job::ShellRemoval => self.shell_removal(),
            _ => self.shell_steps(),
        };
        if !steps.is_empty() {
            self.dialog = Some(Dialog::Review {
                steps,
                chosen: Vec::new(),
                job,
            });
        }
    }

    fn install(&mut self) -> Task<Message> {
        let Some(Dialog::Review { steps, chosen, job }) = self.dialog.take() else {
            return Task::none();
        };
        let stop = Stop::default();
        // Not used by the steps for the shell.
        let backup = self.opened.as_ref().map(|o| o.path.clone());
        let backup = backup.unwrap_or_default();
        // One channel for everything, so the end can't overtake the last events.
        let (sender, receiver) = mpsc::unbounded();
        let work = {
            let (steps, stop) = (steps.clone(), stop.clone());
            async move {
                // Sending fails only if the app is closing.
                install::run(&steps, &backup, &stop, &|event| {
                    let _ = sender.unbounded_send(Message::Installing(event));
                })
                .await;
                let _ = sender.unbounded_send(Message::InstallFinished);
            }
        };
        self.dialog = Some(Dialog::Installing(Install {
            steps: steps.into_iter().map(|s| (s, StepState::Waiting)).collect(),
            chosen,
            log: VecDeque::new(),
            fraction: 0.0,
            stop,
            finished: false,
            job,
        }));
        Task::batch([Task::future(work).discard(), Task::stream(receiver)])
    }

    fn installing(&self) -> bool {
        match &self.dialog {
            Some(Dialog::Installing(install)) => !install.finished,
            Some(Dialog::Update(updating)) => matches!(updating.state, UpdateState::Running(..)),
            _ => false,
        }
    }

    /// Whether the check after an installation is complete.
    pub fn verified(&self) -> bool {
        if matches!(&self.dialog, Some(Dialog::Installing(i)) if i.job != Job::Restore) {
            return self.shell.state.is_some();
        }
        self.opened
            .as_ref()
            .is_some_and(|o| matches!(o.check, Check::Done(_) | Check::Failed(_)))
    }

    /// Entries that should have been installed but were not.
    pub fn still_missing(&self) -> Vec<usize> {
        let Some(Dialog::Installing(install)) = &self.dialog else {
            return Vec::new();
        };
        let missing = |i: &&usize| self.entry(**i).is_some_and(|(_, on)| on != Some(true));
        install.chosen.iter().filter(missing).copied().collect()
    }

    fn backup_options(&self) -> Dialog {
        let links = self
            .selected_programs()
            .filter(|p| !p.has_source())
            .filter_map(|p| match &p.origin {
                Origin::AppImage { path, .. } => {
                    let link = self.config.appimage_links.get(path);
                    Some((
                        path.clone(),
                        p.name.clone(),
                        link.cloned().unwrap_or_default(),
                    ))
                }
                _ => None,
            })
            .collect();
        Dialog::Options {
            include_files: false,
            links,
        }
    }

    /// Empty links are fine, they are optional. Included files need none.
    pub fn links_valid(&self) -> bool {
        match &self.dialog {
            Some(Dialog::Options {
                include_files,
                links,
            }) => *include_files || links.iter().all(|(.., l)| link_ok(l)),
            _ => false,
        }
    }

    fn save(&mut self, path: PathBuf) -> Task<Message> {
        let Some(Dialog::Options {
            include_files,
            links,
        }) = &self.dialog
        else {
            return Task::none();
        };
        for (appimage, _, link) in links {
            let link = link.trim();
            if link.is_empty() {
                self.config.appimage_links.remove(appimage);
            } else if backup::is_link(link) {
                self.config
                    .appimage_links
                    .insert(appimage.clone(), link.into());
            }
        }
        let request = Request {
            system: self.system.clone(),
            programs: self.selected_programs().cloned().collect(),
            links: self.config.appimage_links.clone(),
            include_files: *include_files,
        };
        let progress = Arc::new(Progress::default());
        self.dialog = Some(Dialog::Saving(progress.clone()));
        self.notice = None;

        // Only a convenience for next time, so a failure must not stop the backup.
        self.save_config();
        let count = request.programs.len();
        let target = path.clone();
        let work = move || {
            let target = with_extension(target, request.include_files)?;
            backup::save(&target, &request, &progress)?;
            Ok(target)
        };
        Task::perform(blocking(work), move |result| match result {
            Ok(target) => Message::Saved(target, count, Ok(())),
            Err(e) => Message::Saved(path.clone(), count, Err(e)),
        })
    }

    pub fn is_selected(&self, program: &Program) -> bool {
        self.selected.contains(&program.key())
    }

    /// The ticked programs, including those hidden by a filter or search.
    pub fn selected_programs(&self) -> impl Iterator<Item = &Program> {
        self.scans
            .iter()
            .filter_map(|s| match s {
                ScanState::Done(items) => Some(items),
                _ => None,
            })
            .flatten()
            .map(|i| &i.program)
            .filter(|p| self.is_selected(p))
    }

    pub fn selected_count(&self) -> usize {
        self.selected_programs().count()
    }

    /// The items the list of installed programs shows.
    pub fn shown(&self) -> impl Iterator<Item = &Item> {
        self.visible.iter().filter_map(|at| self.item(*at))
    }

    pub fn entry(&self, i: usize) -> Option<(&Entry, Option<bool>)> {
        let opened = self.opened.as_ref()?;
        let installed = opened.installed.get(i).copied().flatten();
        Some((opened.backup.programs.get(i)?, installed))
    }

    /// How many entries of the opened backup come from a source.
    pub fn count_entries(&self, source: Option<Source>) -> usize {
        self.opened.as_ref().map_or(0, |o| {
            let programs = o.backup.programs.iter();
            programs
                .filter(|e| source.is_none_or(|s| s == e.source()))
                .count()
        })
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
        self.refresh_entries();
    }

    fn refresh_entries(&mut self) {
        let Some(mut opened) = self.opened.take() else {
            self.visible_entries.clear();
            return;
        };
        let programs = self
            .scans
            .iter()
            .filter_map(|s| match s {
                ScanState::Done(items) => Some(items),
                _ => None,
            })
            .flatten()
            .map(|i| &i.program);
        let empty = HashSet::new();
        let here = Installed::new(self.packages.as_ref().unwrap_or(&empty), programs);
        let same = same_kind(&opened.backup.system, &self.system);
        opened.installed = opened
            .backup
            .programs
            .iter()
            .enumerate()
            .map(|(i, entry)| {
                let known = match entry.source() {
                    Source::Native => self.packages.is_some(),
                    source => match &self.scans[index(source)] {
                        ScanState::Done(_) => true,
                        // Without Flatpak no Flatpak app is installed.
                        ScanState::Failed(e) => *e == ScanError::NotInstalled,
                        ScanState::Running => false,
                    },
                };
                let replaced = || {
                    let other = opened.replacements.get(&i);
                    other.is_some_and(|(found, _)| here.has_package(&found.name))
                };
                known.then(|| here.contains(entry, same) || replaced())
            })
            .collect();

        let mut visible: Vec<(String, usize)> = opened
            .backup
            .programs
            .iter()
            .zip(&opened.installed)
            .enumerate()
            .filter(|(_, (entry, installed))| {
                let show = match self.show {
                    Show::All => true,
                    Show::Missing => **installed == Some(false),
                    Show::Installed => **installed == Some(true),
                };
                show && self.filter.is_none_or(|f| f == entry.source())
                    && entry.matches(&self.query)
            })
            .map(|(i, (entry, _))| (entry.name.to_lowercase(), i))
            .collect();
        visible.sort();
        self.visible_entries = visible.into_iter().map(|(_, i)| i).collect();
        self.opened = Some(opened);
    }
}

impl Install {
    fn apply(&mut self, event: Event) {
        const MAX_LINES: usize = 500;
        let mut set = |i: usize, state| {
            if let Some(step) = self.steps.get_mut(i) {
                step.1 = state;
            }
        };
        match event {
            Event::Started(i) => {
                set(i, StepState::Running);
                self.fraction = 0.0;
            }
            Event::Finished(i, result) => {
                set(
                    i,
                    result.map_or_else(StepState::Failed, |()| StepState::Done),
                );
                self.fraction = 0.0;
            }
            Event::Progress(fraction) => self.fraction = fraction,
            Event::Line(line) => {
                self.log.push_back(line);
                if self.log.len() > MAX_LINES {
                    self.log.pop_front();
                }
            }
        }
    }

    pub fn failed(&self) -> usize {
        let failed = |s: &&(Step, StepState)| matches!(s.1, StepState::Failed(_));
        self.steps.iter().filter(failed).count()
    }

    /// Of all steps, from 0 to 1.
    pub fn progress(&self) -> f32 {
        let done = |s: &&(Step, StepState)| matches!(s.1, StepState::Done | StepState::Failed(_));
        let done = self.steps.iter().filter(done).count();
        (done as f32 + self.fraction) / self.steps.len().max(1) as f32
    }
}

pub fn index(source: Source) -> usize {
    match source {
        Source::Native => 0,
        Source::Flatpak => 1,
        Source::AppImage => 2,
    }
}

/// Under which name the icon of a program is found for a backup entry.
fn icon_key(program: &Program) -> String {
    match &program.origin {
        Origin::AppImage { path, .. } => path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        _ => program.technical_name(),
    }
}

pub fn link_ok(link: &str) -> bool {
    link.trim().is_empty() || backup::is_link(link.trim())
}

/// Runs slow file work off the interface thread.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, BackupError> + Send + 'static,
) -> Result<T, BackupError> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|e| Err(BackupError::Damaged(e.to_string())))
}

fn extension(include_files: bool) -> &'static str {
    if include_files { "zip" } else { "json" }
}

/// Adds the file extension if the user left it out. The file dialog has only asked about
/// replacing the name that was typed, so another existing file is not overwritten.
fn with_extension(path: PathBuf, include_files: bool) -> Result<PathBuf, BackupError> {
    let ext = extension(include_files);
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
    {
        return Ok(path);
    }
    let mut name = path.into_os_string();
    name.push(format!(".{ext}"));
    let path = PathBuf::from(name);
    if path.exists() {
        return Err(BackupError::Write(path, "the file already exists".into()));
    }
    Ok(path)
}

async fn choose_target(include_files: bool) -> Option<PathBuf> {
    let ext = extension(include_files);
    let date = chrono::Local::now().format("%Y-%m-%d");
    let file = rfd::AsyncFileDialog::new()
        .set_title("Save backup")
        .set_file_name(format!("reseed-{date}.{ext}"))
        .add_filter("Reseed backup", &[ext])
        .save_file()
        .await?;
    Some(file.path().to_path_buf())
}

/// Whether the browser was started.
async fn browse(url: String) -> bool {
    let status = tokio::process::Command::new("xdg-open").arg(url).status();
    status.await.is_ok_and(|s| s.success())
}

async fn choose_folder(title: &str) -> Option<PathBuf> {
    let dialog = rfd::AsyncFileDialog::new().set_title(title);
    Some(dialog.pick_folder().await?.path().to_path_buf())
}

async fn choose_backup() -> Option<PathBuf> {
    let file = rfd::AsyncFileDialog::new()
        .set_title("Open backup")
        .add_filter("Reseed backup", &["json", "zip"])
        .pick_file()
        .await?;
    Some(file.path().to_path_buf())
}

async fn load(
    source: Source,
    system: System,
    folders: Vec<PathBuf>,
) -> Result<Vec<Item>, ScanError> {
    let programs = scan(source, &system, folders).await?;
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
        Key::Named(Named::Escape) => Some(Message::Escape),
        Key::Named(Named::F5) => Some(Message::Rescan),
        Key::Character("f") if modifiers.command() => Some(Message::FocusSearch),
        Key::Character("s") if modifiers.command() => Some(Message::NewBackup),
        Key::Character("o") if modifiers.command() => Some(Message::ChooseBackup),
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
                homepage: None,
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
            remote_url: None,
            installation: "user".into(),
        };
        item(name, true, origin)
    }

    fn app() -> App {
        let (mut app, _) = App::with_config(Config::default(), false);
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
        let _ = app.update(Message::Escape);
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

    #[test]
    fn apps_are_ticked_and_choices_survive_a_rescan() {
        let mut app = app();
        let ticked = |app: &App| {
            let mut names: Vec<_> = app.selected_programs().map(|p| p.name.clone()).collect();
            names.sort();
            names
        };
        assert_eq!(ticked(&app), ["Zed", "gimp"]);
        let _ = app.update(Message::Toggle(native("Zed", true).program.key()));
        let _ = app.update(Message::Rescan);
        let _ = app.update(Message::Scanned {
            run: app.run,
            source: Source::Native,
            result: Ok(vec![native("New", true), native("Zed", true)]),
        });
        assert_eq!(ticked(&app), ["New"]);

        // Only touches what the list shows.
        let _ = app.update(Message::Search("zed".into()));
        let _ = app.update(Message::ToggleShown(true));
        assert_eq!(ticked(&app), ["New", "Zed"]);
        let _ = app.update(Message::ToggleShown(false));
        assert_eq!(ticked(&app), ["New"]);
    }

    fn backup() -> Backup {
        serde_json::from_str(
            r#"{"format":"reseed-backup","version":1,"created":"2026-12-25T12:00:00Z",
            "system":{"name":"X","manager":null,"arch":"x86_64"},"programs":[
            {"name":"Zed","source":"native","package":"zed","arch":"x86_64","repo":null},
            {"name":"Vim","source":"native","package":"vim","arch":"x86_64","repo":null},
            {"name":"GIMP","source":"flatpak","app_id":"org.gimp","branch":"stable",
             "arch":"x86_64","remote":"flathub","remote_url":null,"installation":"user"}]}"#,
        )
        .unwrap()
    }

    #[test]
    fn compares_an_opened_backup() {
        let mut app = app();
        let _ = app.update(Message::Loaded("/b.json".into(), Ok(backup())));
        assert_eq!(app.page, Page::Restore);
        let status = |app: &App| app.opened.as_ref().unwrap().installed.clone();
        // System packages aren't known yet.
        assert_eq!(status(&app), [None, None, Some(true)]);
        let _ = app.update(Message::Packages {
            run: app.run,
            result: Ok(["zed.x86_64".to_string()].into()),
        });
        assert_eq!(status(&app), [Some(true), Some(false), Some(true)]);
        let _ = app.update(Message::Show(Show::Missing));
        assert_eq!(app.visible_entries, [1]);

        // A file that can't be opened doesn't close the current one.
        let _ = app.update(Message::Loaded(
            "/c.json".into(),
            Err(BackupError::NotABackup),
        ));
        assert!(app.opened.is_some());
        assert!(!app.notice.as_ref().unwrap().ok);
    }

    fn package(id: &str) -> Action {
        Action::Package(id.into())
    }

    /// With an opened backup of which Vim and GIMP are missing.
    fn restoring() -> App {
        let mut app = app();
        let _ = app.update(Message::Scanned {
            run: app.run,
            source: Source::Flatpak,
            result: Ok(vec![]),
        });
        let _ = app.update(Message::Loaded("/b.json".into(), Ok(backup())));
        let _ = app.update(Message::Packages {
            run: app.run,
            result: Ok(["zed.x86_64".to_string()].into()),
        });
        assert_eq!(app.opened.as_ref().unwrap().check, Check::Running);
        let gone = Action::Unavailable(restore::Reason::NotFound);
        let _ = app.update(Message::Checked {
            run: app.check_run,
            result: Ok([(1, package("vim.x86_64")), (2, gone)].into()),
        });
        app
    }

    #[test]
    fn only_available_entries_can_be_chosen() {
        let mut app = restoring();
        assert_eq!(app.visible_entries, [2, 1]);
        assert_eq!(app.chosen(), [1]);
        let _ = app.update(Message::ToggleEntry(1));
        assert!(app.chosen().is_empty());
        let _ = app.update(Message::Review);
        assert!(app.dialog.is_none());
        let _ = app.update(Message::ToggleShownEntries(true));
        assert_eq!(app.chosen(), [1]);
        // Results of an older check are ignored.
        let _ = app.update(Message::Checked {
            run: app.check_run - 1,
            result: Ok(HashMap::new()),
        });
        assert_eq!(app.chosen(), [1]);
    }

    #[test]
    fn a_replacement_can_be_picked_and_undone() {
        let mut app = restoring();
        app.system.manager = Some(reseed_core::system::Manager::Pacman);
        let _ = app.update(Message::Find(2));
        assert!(app.dialog.is_none(), "Flatpaks have no replacement");
        let _ = app.update(Message::Find(1));
        assert!(app.dialog.is_none(), "available anyway");

        let gone = Action::Unavailable(restore::Reason::NoMatch);
        app.opened.as_mut().unwrap().check = Check::Done([(1, gone)].into());
        assert!(app.chosen().is_empty());
        let _ = app.update(Message::Find(1));
        let found = Found {
            name: "gvim".into(),
            arch: "x86_64".into(),
            summary: String::new(),
        };
        let _ = app.update(Message::FindDone {
            run: app.find_run - 1,
            result: Ok(vec![]),
        });
        assert!(
            matches!(&app.dialog, Some(Dialog::Find(f)) if matches!(f.results, Results::Searching))
        );
        let _ = app.update(Message::Replace(found));
        assert_eq!(app.chosen(), [1]);
        assert_eq!(app.action(1), Some(&package("gvim")));

        let _ = app.update(Message::Find(1));
        let _ = app.update(Message::KeepOriginal);
        assert!(app.chosen().is_empty());

        // Counts as installed once the replacement is there.
        let _ = app.update(Message::Find(1));
        let _ = app.update(Message::Replace(Found {
            name: "gvim".into(),
            arch: "x86_64".into(),
            summary: String::new(),
        }));
        let _ = app.update(Message::Packages {
            run: app.run,
            result: Ok(["gvim.x86_64".to_string()].into()),
        });
        assert_eq!(app.entry(1).unwrap().1, Some(true));
    }

    #[test]
    fn settings_apply_immediately() {
        let mut app = app();
        let _ = app.update(Message::Theme(ThemeChoice::Dark));
        assert!(app.theme().extended_palette().is_dark);
        let _ = app.update(Message::SystemTheme(Mode::Light));
        assert!(app.theme().extended_palette().is_dark);

        let _ = app.update(Message::FolderAdded(None));
        assert!(!app.scanning());
        let _ = app.update(Message::FolderAdded(Some("/games".into())));
        let _ = app.update(Message::FolderAdded(Some("/games".into())));
        assert!(app.scanning());
        let _ = app.update(Message::RestoreFolder(Some("/apps".into())));
        let folders: Vec<PathBuf> = vec!["/games".into(), "/apps".into()];
        assert_eq!(app.config.extra_folders(), folders);
        let _ = app.update(Message::RemoveFolder(0));
        let _ = app.update(Message::RemoveFolder(5));
        assert!(app.config.appimage_folders.is_empty());
    }

    #[test]
    fn sets_up_the_shell() {
        let mut app = app();
        let _ = app.update(Message::Page(Page::Shell));
        assert!(app.shell_steps().is_empty());
        let state = ShellState {
            home: "/home/me".into(),
            zsh: true,
            git: true,
            oh_my_zsh: true,
            plugins: vec![
                "zsh-autosuggestions".into(),
                "zsh-syntax-highlighting".into(),
            ],
            starship: Some("/usr/bin/starship".into()),
            zshrc: true,
            ..ShellState::default()
        };
        let _ = app.update(Message::ShellRead(Some(state.clone())));
        let _ = app.update(Message::ShellOffers(Offers {
            starship: Err("installed".into()),
            presets: Ok(vec!["jetpack".into()]),
            fonts: Err("offline".into()),
        }));
        let _ = app.update(Message::ShellReview);
        assert!(app.dialog.is_none());

        let _ = app.update(Message::ShellPreset(Some("jetpack".into())));
        let _ = app.update(Message::ShellReview);
        // No backup is open. The returned tasks are not run, so nothing is changed.
        let _ = app.update(Message::Install);
        let failed = Event::Finished(0, Err("broken".into()));
        let _ = app.update(Message::Installing(failed));
        let _ = app.update(Message::InstallFinished);
        assert!(!app.verified());
        let _ = app.update(Message::ShellRead(Some(state.clone())));
        assert!(app.verified());
        let _ = app.update(Message::Retry);
        assert!(matches!(&app.dialog, Some(Dialog::Review { steps, .. }) if steps.len() == 1));

        let _ = app.update(Message::Install);
        let _ = app.update(Message::Installing(Event::Finished(0, Ok(()))));
        let _ = app.update(Message::InstallFinished);
        let _ = app.update(Message::ShellRead(Some(state)));
        assert!(app.shell_steps().is_empty());
        let _ = app.update(Message::CloseDialog);

        // The list is on another page.
        let _ = app.update(Message::Filter(Some(Source::Native)));
        assert_eq!(app.page, Page::Installed);
    }

    #[test]
    fn removes_parts_of_the_shell() {
        let mut app = app();
        let _ = app.update(Message::Page(Page::Shell));
        let _ = app.update(Message::ShellRemove);
        assert!(app.dialog.is_none(), "nothing is known yet");
        let state = ShellState {
            home: "/nobody".into(),
            oh_my_zsh: true,
            prompt: true,
            ..ShellState::default()
        };
        let _ = app.update(Message::ShellRead(Some(state.clone())));
        let _ = app.update(Message::ShellRemove);
        let _ = app.update(Message::ShellRemoveReview);
        assert!(matches!(app.dialog, Some(Dialog::ShellRemoval)));
        for part in [Part::Prompt, Part::OhMyZsh, Part::Prompt, Part::Prompt] {
            let _ = app.update(Message::ShellPart(part));
        }
        let _ = app.update(Message::ShellRemoveReview);
        assert!(matches!(&app.dialog, Some(Dialog::Review { steps, .. }) if steps.len() == 2));

        // One of them does not work. The returned tasks are not run.
        let _ = app.update(Message::Install);
        let _ = app.update(Message::InstallFinished);
        assert!(app.shell.offers.is_none());
        let left = ShellState {
            oh_my_zsh: false,
            ..state
        };
        let _ = app.update(Message::ShellRead(Some(left)));
        assert!(app.verified());
        let _ = app.update(Message::Retry);
        assert!(matches!(&app.dialog, Some(Dialog::Review { steps, .. }) if steps.len() == 1));
        let _ = app.update(Message::CloseDialog);
        // The next time, nothing is chosen.
        let _ = app.update(Message::ShellRemove);
        assert!(app.shell.remove.is_empty());
    }

    fn new_version(kind: Option<update::Kind>) -> Update {
        Update {
            version: "9.0.0".into(),
            kind,
            notes: vec![
                update::Notes {
                    version: "9.0.0".into(),
                    text: "- **Fast**: see [this](https://example.org)".into(),
                },
                update::Notes {
                    version: "8.0.0".into(),
                    text: String::new(),
                },
            ],
        }
    }

    #[test]
    fn updates_itself() {
        let state = |app: &App| match &app.dialog {
            Some(Dialog::Update(updating)) => match &updating.state {
                UpdateState::Ready => "ready".to_string(),
                UpdateState::Running(progress, _) => format!("running {progress}"),
                UpdateState::Done => "done".into(),
                UpdateState::Failed(e) => e.clone(),
            },
            _ => "closed".into(),
        };
        let mut app = app();
        // Has to be installed by hand, but shows what is new.
        app.update = Some(new_version(None));
        let _ = app.update(Message::GetUpdate);
        let _ = app.update(Message::InstallUpdate);
        assert_eq!(state(&app), "ready");
        assert!(matches!(&app.dialog, Some(Dialog::Update(u)) if u.notes.len() == 1));
        let _ = app.update(Message::CloseDialog);

        app.update = Some(new_version(Some(update::Kind::AppImage("/a".into()))));
        let _ = app.update(Message::GetUpdate);
        assert_eq!(state(&app), "ready");
        // The returned tasks are not run, so nothing is downloaded.
        let _ = app.update(Message::InstallUpdate);
        let _ = app.update(Message::UpdateProgress(0.5));
        let _ = app.update(Message::Escape);
        let _ = app.update(Message::InstallUpdate);
        assert_eq!(state(&app), "running 0.5");
        let _ = app.update(Message::UpdateFinished(Err("broken".into())));
        assert_eq!(state(&app), "broken");

        let _ = app.update(Message::InstallUpdate);
        let _ = app.update(Message::CloseDialog);
        assert_eq!(state(&app), "running 0");
        let _ = app.update(Message::UpdateFinished(Err("Stopped".into())));
        assert_eq!(state(&app), "closed");

        let _ = app.update(Message::GetUpdate);
        let _ = app.update(Message::InstallUpdate);
        let _ = app.update(Message::UpdateFinished(Ok(())));
        assert_eq!(state(&app), "done");
        assert!(app.update.is_none());
    }

    #[test]
    fn tells_about_new_versions() {
        let mut app = app();
        let _ = app.update(Message::UpdateChecked(Err("offline".into())));
        assert!(app.update.is_none() && app.notice.is_none());
        let _ = app.update(Message::UpdateChecked(Ok(Some(new_version(None)))));
        assert_eq!(app.update, Some(new_version(None)));
        let _ = app.update(Message::UpdateCheck(false));
        // The answer to an earlier question.
        let _ = app.update(Message::UpdateChecked(Ok(Some(new_version(None)))));
        assert!(app.update.is_none() && app.config.no_update_check);

        let _ = app.update(Message::Browsed("https://a".into(), false));
        assert!(app.notice.is_some_and(|n| n.text.ends_with("https://a")));
    }

    #[test]
    fn installs_after_a_review_and_offers_a_retry() {
        let mut app = restoring();
        let _ = app.update(Message::Install);
        assert!(app.dialog.is_none(), "needs a review first");
        let _ = app.update(Message::Review);
        assert!(matches!(&app.dialog, Some(Dialog::Review { steps, .. }) if steps.len() == 1));
        // The returned task is dropped here, so nothing is really installed.
        let _ = app.update(Message::Install);
        let _ = app.update(Message::Installing(Event::Started(0)));
        let _ = app.update(Message::Escape);
        assert!(app.installing());
        let failed = Event::Finished(0, Err("no".into()));
        let _ = app.update(Message::Installing(failed));
        let _ = app.update(Message::InstallFinished);
        assert!(!app.installing());
        assert!(!app.verified());

        for source in Source::ALL {
            let _ = app.update(Message::Scanned {
                run: app.run,
                source,
                result: Ok(vec![]),
            });
        }
        let _ = app.update(Message::Packages {
            run: app.run,
            result: Ok(HashSet::new()),
        });
        let _ = app.update(Message::Checked {
            run: app.check_run,
            result: Ok([(1, package("vim.x86_64"))].into()),
        });
        assert!(app.verified());
        assert_eq!(app.still_missing(), [1]);
        let _ = app.update(Message::Retry);
        assert!(matches!(app.dialog, Some(Dialog::Review { .. })));
    }

    #[test]
    fn dialog_blocks_shortcuts_and_checks_links() {
        let mut app = app();
        let _ = app.update(Message::Scanned {
            run: app.run,
            source: Source::AppImage,
            result: Ok(vec![item(
                "Notes",
                true,
                Origin::AppImage {
                    path: "/notes".into(),
                    size: 1,
                    update_info: None,
                },
            )]),
        });
        let _ = app.update(Message::NewBackup);
        assert!(app.links_valid());
        let _ = app.update(Message::Link(0, "notes.example".into()));
        assert!(!app.links_valid());
        let _ = app.update(Message::IncludeFiles(true));
        assert!(app.links_valid());
        let _ = app.update(Message::IncludeFiles(false));
        let _ = app.update(Message::Link(0, "https://notes.example ".into()));
        assert!(app.links_valid());
        let _ = app.update(Message::Rescan);
        assert!(!app.scanning());
        let _ = app.update(Message::Escape);
        assert!(app.dialog.is_none());
    }

    #[test]
    fn never_replaces_a_file_the_dialog_did_not_ask_about() {
        let dir = std::env::temp_dir().join(format!("reseed-ext-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.json"), "").unwrap();
        let taken = with_extension(dir.join("a"), false);
        let typed = with_extension(dir.join("a.json"), false);
        let free = with_extension(dir.join("a"), true);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(matches!(taken, Err(BackupError::Write(..))));
        assert_eq!(typed, Ok(dir.join("a.json")));
        assert_eq!(free, Ok(dir.join("a.zip")));
    }
}
