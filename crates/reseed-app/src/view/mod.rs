//! The window: navigation on the left, the current page on the right.

mod dialog;
mod find;
mod install;
mod installed;
mod list;
mod restore;
mod settings;
mod shell;
mod update;

use iced::widget::{
    Column, button, column, container, opaque, row, space, stack, text, text_input,
};
use iced::{Alignment, Element, Length, Padding, Theme};
use reseed_core::model::Source;
use reseed_core::scan::ScanError;

use crate::app::{App, Message, Page, SEARCH, ScanState, index};
use crate::icons::{Icon, icon};
use crate::style::{self, BOLD};

impl App {
    pub fn view(&self) -> Element<'_, Message> {
        let page = match self.page {
            Page::Installed => self.installed_page(),
            Page::Restore => self.restore_page(),
            Page::Shell => self.shell_page(),
            Page::Settings => self.settings_page(),
        };
        let window = row![self.sidebar(), page];
        match &self.dialog {
            None => window.into(),
            Some(dialog) => stack![
                window,
                opaque(
                    container(self.dialog(dialog))
                        .center(Length::Fill)
                        .padding(24)
                        .style(style::backdrop)
                )
            ]
            .into(),
        }
    }

    fn sidebar(&self) -> Element<'_, Message> {
        let logo = row![
            icon(Icon::Logo, 26.0, style::primary),
            text("Reseed").size(20).font(BOLD)
        ]
        .spacing(9)
        .align_y(Alignment::Center);

        let page =
            |symbol, label, page| nav(symbol, label, None, self.page == page, Message::Page(page));
        let pages = column![
            page(Icon::Check, "Installed", Page::Installed),
            page(Icon::Restore, "Restore", Page::Restore),
        ]
        .spacing(3);

        let group = |name| {
            let name = text(name).size(12).font(BOLD).style(style::muted_text);
            column![container(name).padding(Padding::from([3, 10]))].spacing(3)
        };
        let mut sources = group("Sources").push(self.source(None));
        for source in Source::ALL {
            sources = sources.push(self.source(Some(source)));
        }
        let setup = group("Setup").push(page(Icon::Terminal, "Shell", Page::Shell));
        let logo = container(logo).padding(Padding::from([0, 8]));
        let bar = column![logo, pages, sources, setup].spacing(22);

        container(
            bar.push(space::vertical())
                .push(self.update.as_ref().map(|update| {
                    nav(
                        Icon::Link,
                        format!("Get version {}", update.version),
                        None,
                        true,
                        Message::GetUpdate,
                    )
                }))
                .push(page(Icon::Settings, "Settings", Page::Settings))
                .push(
                    container(text(&self.system.name).size(12).style(style::muted_text))
                        .padding(Padding::from([0, 8])),
                ),
        )
        .padding([20, 12])
        .width(230)
        .height(Length::Fill)
        .style(style::sidebar)
        .into()
    }

    /// Filters the list by source. On pages without one, it opens the installed programs.
    fn source(&self, source: Option<Source>) -> Element<'_, Message> {
        let symbol = match source {
            None => Icon::All,
            Some(Source::Native) => Icon::Native,
            Some(Source::Flatpak) => Icon::Flatpak,
            Some(Source::AppImage) => Icon::AppImage,
        };
        let count = match (self.page, source) {
            (Page::Restore, _) if self.opened.is_none() => String::new(),
            (Page::Restore, _) => self.count_entries(source).to_string(),
            (_, None) => {
                let counts = Source::ALL.iter().filter_map(|s| self.count(*s));
                counts.sum::<usize>().to_string()
            }
            (_, Some(s)) => match (&self.scans[index(s)], self.count(s)) {
                (ScanState::Running, _) => "…".into(),
                (_, Some(n)) => n.to_string(),
                _ => "–".into(),
            },
        };
        nav(
            symbol,
            source.map_or("All sources", source_name),
            Some(count),
            self.filter == source && matches!(self.page, Page::Installed | Page::Restore),
            Message::Filter(source),
        )
    }

    fn search(&self) -> Element<'_, Message> {
        row![
            icon(Icon::Search, 16.0, style::muted),
            text_input("Search by name, package or description", &self.query)
                .id(SEARCH)
                .on_input(Message::Search)
                .size(14)
                .padding([9, 12])
                .style(style::input),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
    }

    /// Result of the last action and problems with sources.
    fn add_notices<'a>(&'a self, mut page: Column<'a, Message>) -> Column<'a, Message> {
        if let Some(notice) = &self.notice {
            let (symbol, look): (_, fn(&Theme) -> container::Style) = if notice.ok {
                (Icon::Check, style::success_notice)
            } else {
                (Icon::Alert, style::notice)
            };
            let close = button(icon(Icon::Close, 14.0, style::muted))
                .padding(3)
                .style(style::nav(false))
                .on_press(Message::CloseNotice);
            page = page.push(message(
                symbol,
                notice.text.clone(),
                Some(close.into()),
                look,
            ));
        }
        for source in Source::ALL {
            page = page.push(self.problem(source));
        }
        page
    }

    /// Tells the user if a source could not be read.
    fn problem(&self, source: Source) -> Option<Element<'_, Message>> {
        let ScanState::Failed(error) = &self.scans[index(source)] else {
            return None;
        };
        let reason = match error {
            // Nothing is wrong if Flatpak isn't used here.
            ScanError::NotInstalled if source != Source::Native => return None,
            ScanError::Unsupported => format!("{error}. Flatpaks and AppImages still work."),
            _ => format!("{} could not be listed: {error}", source_name(source)),
        };
        Some(message(Icon::Alert, reason, None, style::notice))
    }
}

fn message<'a>(
    symbol: Icon,
    content: String,
    action: Option<Element<'a, Message>>,
    look: fn(&Theme) -> container::Style,
) -> Element<'a, Message> {
    container(
        row![
            icon(symbol, 16.0, style::muted),
            text(content).size(13).width(Length::Fill)
        ]
        .push(action)
        .spacing(9)
        .align_y(Alignment::Center),
    )
    .padding([9, 12])
    .style(look)
    .into()
}

fn nav<'a>(
    symbol: Icon,
    label: impl text::IntoFragment<'a>,
    count: Option<String>,
    selected: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let color = if selected {
        style::primary
    } else {
        style::muted
    };
    let content = row![
        icon(symbol, 17.0, color),
        text(label).size(14),
        space::horizontal(),
        text(count.unwrap_or_default())
            .size(12)
            .style(style::muted_text),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    button(content)
        .padding([9, 10])
        .width(Length::Fill)
        .style(style::nav(selected))
        .on_press(on_press)
        .into()
}

fn page_frame<'a>(page: Column<'a, Message>) -> Element<'a, Message> {
    container(page.spacing(16))
        .padding(Padding::from([20, 24]))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn title<'a>(name: String, subtitle: String) -> Element<'a, Message> {
    column![
        text(name).size(22).font(BOLD),
        text(subtitle).size(13).style(style::muted_text)
    ]
    .spacing(3)
    .width(Length::Fill)
    .into()
}

/// Switch with one selected option.
fn segments<'a, const N: usize>(options: [(String, bool, Message); N]) -> Element<'a, Message> {
    let buttons = options.map(|(label, selected, on_press)| {
        button(text(label).size(13))
            .padding([6, 12])
            .style(style::segment(selected))
            .on_press(on_press)
            .into()
    });
    container(row(buttons).spacing(2))
        .padding(3)
        .style(style::track)
        .into()
}

fn secondary<'a>(symbol: Icon, label: &'a str, on: Option<Message>) -> Element<'a, Message> {
    button(
        row![icon(symbol, 15.0, style::muted), text(label).size(14)]
            .spacing(7)
            .align_y(Alignment::Center),
    )
    .padding([8, 13])
    .style(style::secondary)
    .on_press_maybe(on)
    .into()
}

fn primary<'a>(label: String, on: Option<Message>) -> Element<'a, Message> {
    button(text(label).size(14).font(BOLD))
        .padding([8, 15])
        .style(style::primary_button)
        .on_press_maybe(on)
        .into()
}

fn source_name(source: Source) -> &'static str {
    match source {
        Source::Native => "System packages",
        Source::Flatpak => "Flatpak",
        Source::AppImage => "AppImage",
    }
}

/// "1 program", "5 programs"
fn programs(n: usize) -> String {
    format!("{n} {}", if n == 1 { "program" } else { "programs" })
}
