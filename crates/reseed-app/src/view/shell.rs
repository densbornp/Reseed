//! Setting up the shell: a fixed selection, a look for the prompt and fonts.

use iced::widget::{
    Column, checkbox, column, container, radio, row, scrollable, space, text, text_input,
};
use iced::{Alignment, Element, Length, Padding};
use reseed_core::shell::{Offers, PLUGINS, Part, State, describe_preset, preset_title, problem};

use super::dialog::{cancel, hint};
use super::settings::{option, section};
use super::{page_frame, primary, secondary, title};
use crate::app::{App, Message, SHELL};
use crate::icons::Icon;
use crate::style::{self, BOLD, Tone};

const PRESETS: &str = "https://starship.rs/presets/";
const FONTS: &str = "https://www.nerdfonts.com/font-downloads";

impl App {
    pub(super) fn shell_page(&self) -> Element<'_, Message> {
        let shell = &self.shell;
        let steps = self.shell_steps().len();
        let ready = shell.state.is_some() && shell.offers.is_some();
        let subtitle = match steps {
            _ if !ready => "Looking at what is installed and available…",
            0 if self.shell_problem().is_some() => "Nothing can be set up at the moment",
            0 => "Everything is set up. You can still choose another look or more fonts.",
            _ => "Installs what is missing and keeps your own settings",
        };
        let header = row![
            title("Shell".into(), subtitle.into()),
            secondary(
                Icon::Refresh,
                "Rescan",
                ready.then_some(Message::ShellReload)
            ),
            secondary(
                Icon::Trash,
                "Remove…",
                (!self.shell_parts().is_empty()).then_some(Message::ShellRemove)
            ),
            primary(
                "Set up…".into(),
                (steps > 0).then_some(Message::ShellReview)
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        let offers = shell.offers.as_ref();
        let mut sections = column![].spacing(16).max_width(820);
        if let Some(state) = &shell.state {
            sections = sections
                .push(section("Included", None, self.included(state)))
                .push(section(
                    "Look of the prompt",
                    None,
                    self.presets(state, offers),
                ))
                .push(section(
                    "Nerd Fonts",
                    Some(
                        "They contain the symbols that many prompts use. Afterwards, choose the \
                         font in the settings of your terminal."
                            .into(),
                    ),
                    self.fonts(state, offers),
                ));
        }
        page_frame(
            self.add_notices(column![header]).push(
                scrollable(sections)
                    .id(SHELL)
                    .style(style::scrollbar)
                    .width(Length::Fill)
                    .height(Length::Fill),
            ),
        )
    }

    /// Asks what to remove. The steps are shown afterwards.
    pub(super) fn shell_removal_dialog(&self) -> Element<'_, Message> {
        let chosen = &self.shell.remove;
        let parts = self.shell_parts();
        let list = parts.into_iter().map(|(part, reason)| {
            let implied = chosen.iter().any(|c| part.belongs_to(c));
            let about = match (&reason, &part) {
                (Some(reason), _) => reason.clone(),
                (_, Part::DefaultShell) => "Makes bash your default shell again".into(),
                (_, Part::Zsh) => "The shell".into(),
                (_, Part::OhMyZsh) => "With all its plugins and your files in it".into(),
                (_, Part::Plugin(_)) => "Plugin of Oh My Zsh".into(),
                (_, Part::Starship) => "The prompt".into(),
                (_, Part::Prompt) => "The look of the prompt".into(),
                (_, Part::Font(_)) => "Nerd Font".into(),
            };
            let on = reason.is_none() && (implied || chosen.contains(&part));
            let label = part.label().to_string();
            let toggle = move |_| Message::ShellPart(part.clone());
            row![
                checkbox(on)
                    .label(label)
                    .on_toggle_maybe((reason.is_none() && !implied).then_some(toggle))
                    .size(16)
                    .text_size(14)
                    .spacing(10)
                    .width(210)
                    .style(style::tick),
                text(about)
                    .size(13)
                    .width(Length::Fill)
                    .style(style::muted_text)
            ]
            .align_y(Alignment::Center)
            .into()
        });
        let list = Column::with_children(list)
            .spacing(10)
            .padding(Padding::default().right(14));
        let ready = !self.shell_removal().is_empty();
        column![
            text("Remove parts of the shell setup").size(18).font(BOLD),
            container(scrollable(list).style(style::scrollbar)).max_height(340),
            hint(
                "Files in your home folder go to the trash, and your own lines in .zshrc stay. \
                 Git is not removed, because other programs use it."
                    .into()
            ),
            row![
                space::horizontal(),
                cancel(),
                primary(
                    "Continue…".into(),
                    ready.then_some(Message::ShellRemoveReview)
                )
            ]
            .spacing(10),
        ]
        .spacing(16)
        .into()
    }

    fn shell_problem(&self) -> Option<&str> {
        problem(self.shell.state.as_ref()?, self.shell.offers.as_ref()?)
    }

    /// The fixed part.
    fn included(&self, state: &State) -> Element<'_, Message> {
        let plugin = |name: &str| match name {
            "git" => "Short commands for Git",
            "docker" => "Completion and short commands for Docker",
            "docker-compose" => "Completion and short commands for Docker Compose",
            "zsh-autosuggestions" => "Suggests commands from your history while you type",
            _ => "Colours commands while you type",
        };
        let mut list = column![
            part("zsh", "The shell", state.zsh),
            part(
                "Oh My Zsh",
                "Manages the settings and plugins of zsh",
                state.oh_my_zsh
            ),
        ]
        .spacing(9);
        for name in PLUGINS {
            list = list.push(part(name, plugin(name), state.has_plugin(name)));
        }
        list = list
            .push(part(
                "Starship",
                "Draws the prompt",
                state.starship.is_some(),
            ))
            .push(part(".zshrc", "Loads all of the above", state.zshrc));
        let offline = self.shell_problem().map(|e| {
            hint(format!(
                "Starship could not be found on GitHub: {e}. Check your connection, then click \
                 Rescan."
            ))
        });
        let default = match &state.login {
            Some((_, false)) => Some(option(
                "Make zsh my default shell",
                self.shell.choice.default_shell,
                Message::ShellDefault,
            )),
            Some((_, true)) => Some(hint("zsh is your default shell.".into())),
            None => Some(hint(
                "Your account is managed elsewhere, so your default shell can't be changed here."
                    .into(),
            )),
        };
        list.push(offline).push(default).into()
    }

    fn presets(&self, state: &State, offers: Option<&Offers>) -> Element<'_, Message> {
        let names = match offers.map(|o| &o.presets) {
            None => return hint("Loading the presets…".into()),
            Some(Err(e)) => return hint(format!("The presets could not be loaded: {e}")),
            Some(Ok(names)) => names.clone(),
        };
        let chosen = &self.shell.choice.preset;
        let choice = |label: String, about: &'static str, preset: Option<String>| {
            let selected = (*chosen == preset).then_some(());
            row![
                radio(label, (), selected, move |()| Message::ShellPreset(
                    preset.clone()
                ))
                .size(16)
                .text_size(14)
                .spacing(10)
                .width(230)
                .style(style::choice),
                text(about).size(13).style(style::muted_text)
            ]
            .align_y(Alignment::Center)
            .into()
        };
        let keep = if state.prompt {
            ("Keep mine", "Your current starship.toml")
        } else {
            ("Default", "How Starship looks without a preset")
        };
        let mut list = Column::new().spacing(9);
        list = list.push(choice(keep.0.into(), keep.1, None));
        for name in names {
            let about = describe_preset(&name).0;
            let about: Element<'_, _> = choice(preset_title(&name), about, Some(name));
            list = list.push(about);
        }
        let needs_font = chosen.as_ref().is_some_and(|name| describe_preset(name).1);
        let mut installed: Vec<&str> = state.fonts.iter().map(String::as_str).collect();
        installed.sort_unstable();
        list.push(needs_font.then(|| {
            hint(if installed.is_empty() {
                "This preset needs a Nerd Font. Without one, your terminal shows boxes.".into()
            } else {
                format!(
                    "This preset needs a Nerd Font in your terminal. Installed: {}",
                    installed.join(", ")
                )
            })
        }))
        .push(row![secondary(
            Icon::Link,
            "See pictures",
            Some(Message::Browse(PRESETS.into()))
        )])
        .into()
    }

    fn fonts(&self, state: &State, offers: Option<&Offers>) -> Element<'_, Message> {
        let fonts = match offers.map(|o| &o.fonts) {
            None => return hint("Loading the list of fonts…".into()),
            Some(Err(e)) => return hint(format!("The fonts could not be loaded: {e}")),
            Some(Ok(fonts)) => fonts,
        };
        let query = self.shell.query.trim().to_lowercase();
        let choice = &self.shell.choice.fonts;
        let found = fonts
            .iter()
            .filter(|f| f.name.to_lowercase().contains(&query));
        let cells: Vec<Element<'_, Message>> = found
            .map(|font| {
                let installed = state.fonts.contains(&font.name);
                let name = font.name.clone();
                let toggle = move |_| Message::ShellFont(name.clone());
                let detail = if installed {
                    "Installed".into()
                } else {
                    format!("{} MB", font.size.div_ceil(1_000_000))
                };
                row![
                    checkbox(installed || choice.contains(&font.name))
                        .label(font.name.clone())
                        .on_toggle_maybe((!installed).then_some(toggle))
                        .size(16)
                        .text_size(13)
                        .spacing(9)
                        .style(style::tick),
                    text(detail).size(12).style(style::muted_text)
                ]
                .spacing(7)
                .width(246)
                .align_y(Alignment::Center)
                .into()
            })
            .collect();
        let empty = cells.is_empty();
        let size: u64 = fonts
            .iter()
            .filter(|f| choice.contains(&f.name))
            .map(|f| f.size)
            .sum();
        let summary = match choice.len() {
            0 => "None selected".into(),
            n => format!("{n} selected, {} MB to download", size.div_ceil(1_000_000)),
        };
        column![
            row![
                text_input("Search fonts", &self.shell.query)
                    .on_input(Message::ShellSearch)
                    .size(13)
                    .padding([7, 10])
                    .width(230)
                    .style(style::input),
                text(summary).size(13).style(style::muted_text),
                space::horizontal(),
                secondary(
                    Icon::Link,
                    "See the fonts",
                    Some(Message::Browse(FONTS.into()))
                ),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
        ]
        .push(empty.then(|| hint("No font matches your search.".into())))
        .push(row(cells).spacing(10).wrap().vertical_spacing(10))
        .spacing(14)
        .into()
    }
}

/// One line of the fixed part.
fn part<'a>(name: &'a str, about: &'a str, installed: bool) -> Element<'a, Message> {
    let (label, tone) = if installed {
        ("Ready", Tone::Good)
    } else {
        ("Missing", Tone::Ready)
    };
    row![
        text(name).size(14).font(BOLD).width(200),
        text(about)
            .size(13)
            .style(style::muted_text)
            .width(Length::Fill),
        container(text(label).size(11).font(BOLD))
            .padding([2, 8])
            .style(style::status(tone)),
    ]
    .align_y(Alignment::Center)
    .into()
}
