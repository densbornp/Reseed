//! An opened backup, compared with this system.

use iced::widget::{column, container, row, text};
use iced::{Alignment, Element, Length};
use reseed_core::backup::{Entry, Kind};
use reseed_core::model::Source;
use reseed_core::system::Manager;

use super::list::{Info, badge, info_row, list};
use super::{page_frame, primary, programs, secondary, segments, title};
use crate::app::{App, Message, Opened, Show};
use crate::icons::{Icon, icon};
use crate::style::{self, BOLD};

impl App {
    pub(super) fn restore_page(&self) -> Element<'_, Message> {
        match &self.opened {
            Some(opened) => self.opened_backup(opened),
            None => {
                let page = self.add_notices(column![title(
                    "Restore".into(),
                    "Compare a backup with this system".into()
                )]);
                page_frame(page.push(nothing_open()))
            }
        }
    }

    fn opened_backup<'a>(&'a self, opened: &'a Opened) -> Element<'a, Message> {
        let backup = &opened.backup;
        let file = opened.path.file_name().unwrap_or_default();
        let created = backup.created.with_timezone(&chrono::Local);
        let subtitle = format!(
            "{}  ·  {}  ·  {}",
            backup.system.name,
            created.format("%Y-%m-%d %H:%M"),
            programs(backup.programs.len())
        );
        let count = |status| opened.installed.iter().filter(|i| **i == status).count();
        let option = |label: String, show| (label, self.show == show, Message::Show(show));
        let header = row![
            title(file.to_string_lossy().into_owned(), subtitle),
            segments([
                option("All".into(), Show::All),
                option(format!("Missing {}", count(Some(false))), Show::Missing),
                option(format!("Installed {}", count(Some(true))), Show::Installed),
            ]),
            secondary(Icon::Open, "Open other…", Some(Message::ChooseBackup)),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        let empty = match self.show {
            _ if !self.query.is_empty() => "No program matches your search.",
            Show::Missing if self.scanning() => "Looking for installed programs…",
            Show::Missing => "Nothing is missing here.",
            _ => "Nothing to show here.",
        };
        let rows = list(self.visible_entries.len(), self.scroll, empty, |i| {
            let (entry, installed) = self.entry(self.visible_entries[i])?;
            Some(self.entry_row(entry, installed, backup.system.manager))
        });
        let page = self.add_notices(column![header, self.search()]);
        page_frame(page.push(rows))
    }

    fn entry_row<'a>(
        &'a self,
        entry: &'a Entry,
        installed: Option<bool>,
        manager: Option<Manager>,
    ) -> Element<'a, Message> {
        let source = entry.source();
        let status = match installed {
            Some(true) => "Installed",
            Some(false) => "Missing",
            None => "Unknown",
        };
        let info = Info {
            icon: self.icons.get(entry.technical_name()),
            name: &entry.name,
            technical_name: entry.technical_name().to_string(),
            summary: &entry.summary,
            version: &entry.version,
            origin: origin(entry),
            source,
            source_label: match source {
                Source::Native => manager.map_or("package", Manager::label),
                Source::Flatpak => "Flatpak",
                Source::AppImage => "AppImage",
            },
        };
        let trailing = container(badge(status, style::status(installed)))
            .width(72)
            .align_x(Alignment::End);
        info_row(None, info, Some(trailing.into()))
    }
}

fn nothing_open<'a>() -> Element<'a, Message> {
    container(
        column![
            icon(Icon::Open, 40.0, style::muted),
            text("Open a backup").size(17).font(BOLD),
            text("See which of its programs are missing on this system.")
                .size(13)
                .style(style::muted_text),
            primary("Open backup…".into(), Some(Message::ChooseBackup)),
        ]
        .spacing(12)
        .align_x(Alignment::Center),
    )
    .center(Length::Fill)
    .style(style::card)
    .into()
}

/// Where the program can come from.
fn origin(entry: &Entry) -> String {
    match &entry.kind {
        Kind::Native { repo, .. } => repo.clone().unwrap_or_else(|| "local file".into()),
        Kind::Flatpak {
            remote_url: None, ..
        } => "local file".into(),
        Kind::Flatpak {
            remote,
            installation,
            ..
        } => format!("{remote} ({installation})"),
        Kind::AppImage {
            included: Some(_), ..
        } => "file in backup".into(),
        Kind::AppImage {
            update_info: Some(_),
            ..
        } => "has download source".into(),
        Kind::AppImage { link: Some(_), .. } => "has link".into(),
        Kind::AppImage { .. } => "no download source".into(),
    }
}
