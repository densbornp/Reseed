//! Theme and AppImage folders. Changes are saved immediately.

use std::path::Path;

use iced::widget::{Column, button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length};
use reseed_core::config::ThemeChoice;
use reseed_core::scan::appimage::FOLDERS;

use super::dialog::hint;
use super::{page_frame, secondary, segments, title};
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

        let sections = column![
            section("Theme", None, appearance.into()),
            section(
                "Look for AppImages in",
                Some(format!("Always included: {} and /opt.", usual.join(", "))),
                search.into(),
            ),
            section("Put restored AppImages in", None, restore.into()),
            section(
                "About",
                None,
                hint(format!(
                    "Reseed {}, open source under the MIT license",
                    env!("CARGO_PKG_VERSION")
                )),
            ),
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

fn section<'a>(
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
