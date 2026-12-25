//! Theme and AppImage folders. Changes are saved immediately.

use std::path::Path;

use iced::widget::{Column, button, checkbox, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length};
use reseed_core::config::ThemeChoice;
use reseed_core::scan::appimage::FOLDERS;
use reseed_core::update::PROJECT;

use super::dialog::hint;
use super::{page_frame, primary, secondary, segments, title};
use crate::app::{App, Message};
use crate::icons::{Icon, icon};
use crate::style::{self, BOLD};

impl App {
    pub(super) fn settings_page(&self) -> Element<'_, Message> {
        let theme = |label: &str, choice| {
            let selected = self.config.theme == choice;
            (label.to_string(), selected, Message::Theme(choice))
        };
        let appearance = row![segments([
            theme("System", ThemeChoice::System),
            theme("Light", ThemeChoice::Light),
            theme("Dark", ThemeChoice::Dark),
        ])];

        let usual: Vec<String> = FOLDERS.iter().map(|f| format!("~/{f}")).collect();
        let folders = self.config.appimage_folders.iter().enumerate();
        let mut search = Column::with_children(folders.map(|(i, folder)| {
            let remove = button(icon(Icon::Close, 14.0, style::muted))
                .padding(4)
                .style(style::nav(false))
                .on_press(Message::RemoveFolder(i));
            row![path(folder), remove]
                .spacing(8)
                .align_y(Alignment::Center)
                .into()
        }))
        .spacing(8);
        search = search.push(secondary(
            Icon::Open,
            "Add folder…",
            Some(Message::AddFolder),
        ));

        let folder = self.config.restore_folder();
        let reset = self
            .config
            .restore_folder
            .is_some()
            .then(|| secondary(Icon::Restore, "Reset", Some(Message::RestoreFolder(None))));
        let restore = row![
            path(&folder),
            secondary(Icon::Open, "Change…", Some(Message::ChooseRestoreFolder))
        ]
        .push(reset)
        .spacing(8)
        .align_y(Alignment::Center);
        let restore = column![
            restore,
            option(
                "Add them to the app menu",
                !self.config.no_menu_entries,
                Message::MenuEntries
            )
        ]
        .spacing(12);

        let version = match &self.update {
            Some(new) => format!("Reseed {VERSION}. Version {} is available.", new.version),
            None => format!("Reseed {VERSION}, open source under the MIT license"),
        };
        let get = self.update.as_ref().map(|new| {
            let label = format!("Get version {}", new.version);
            primary(label, Some(Message::GetUpdate))
        });
        let about = column![
            hint(version),
            row![secondary(
                Icon::Link,
                "GitHub",
                Some(Message::Browse(PROJECT.into()))
            )]
            .push(get)
            .spacing(8),
            option(
                "Look for a new version at startup (asks github.com)",
                !self.config.no_update_check,
                Message::UpdateCheck
            )
        ]
        .spacing(12);

        let sections = column![
            section("Theme", None, appearance.into()),
            section(
                "Look for AppImages in",
                Some(format!("Always included: {} and /opt.", usual.join(", "))),
                search.into(),
            ),
            section("Put restored AppImages in", None, restore.into()),
            section("About", None, about.into()),
        ]
        .spacing(16)
        .max_width(720);
        let page = self.add_notices(column![title(
            "Settings".into(),
            "Changes are saved immediately".into()
        )]);
        page_frame(
            page.push(
                scrollable(sections)
                    .style(style::scrollbar)
                    .width(Length::Fill)
                    .height(Length::Fill),
            ),
        )
    }
}

const VERSION: &str = env!("CARGO_PKG_VERSION");

pub(super) fn option<'a>(
    label: &'a str,
    on: bool,
    change: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    checkbox(on)
        .label(label)
        .on_toggle(change)
        .size(17)
        .text_size(14)
        .spacing(10)
        .style(style::tick)
        .into()
}

pub(super) fn section<'a>(
    name: &'a str,
    note: Option<String>,
    content: Element<'a, Message>,
) -> Element<'a, Message> {
    container(
        column![text(name).size(15).font(BOLD)]
            .push(note.map(hint))
            .push(content)
            .spacing(10),
    )
    .padding(16)
    .width(Length::Fill)
    .style(style::card)
    .into()
}

fn path<'a>(path: &Path) -> Element<'a, Message> {
    container(text(path.display().to_string()).size(13))
        .padding([7, 10])
        .width(Length::Fill)
        .style(style::terminal)
        .into()
}
