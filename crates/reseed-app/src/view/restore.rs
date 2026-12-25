//! An opened backup, compared with this system.

use iced::widget::{button, column, container, row, space, text, tooltip};
use iced::{Alignment, Element, Length, Padding};
use reseed_core::backup::{Entry, Kind};
use reseed_core::model::Source;
use reseed_core::restore::Action;
use reseed_core::system::Manager;

use super::installed::tick;
use super::list::{Info, badge, info_row, list};
use super::{message, page_frame, primary, programs, secondary, segments, title};
use crate::app::{App, Check, Message, Opened, Show};
use crate::icons::{Icon, icon};
use crate::style::{self, BOLD, Tone};

impl App {
    pub(super) fn restore_page(&self) -> Element<'_, Message> {
        match &self.opened {
            Some(opened) => self.opened_backup(opened),
            None => {
                let page = self.add_notices(column![title(
                    "Restore".into(),
                    "Install programs from a backup".into()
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
            Some(self.entry_row(
                self.visible_entries[i],
                entry,
                installed,
                backup.system.manager,
            ))
        });
        let mut page = self.add_notices(column![header, self.search()]);
        if let Check::Failed(reason) = &opened.check {
            let content = format!("It could not be checked what is available: {reason}");
            page = page.push(message(Icon::Alert, content, None, style::notice));
        }
        page_frame(page.push(column![self.choice(opened), rows].spacing(10)))
    }

    /// Ticks everything shown that can be installed, and starts the installation.
    fn choice(&self, opened: &Opened) -> Element<'_, Message> {
        let (mut shown, mut ticked) = (0, 0);
        for i in self.shown_installable() {
            shown += 1;
            ticked += usize::from(self.is_chosen(i));
        }
        let all = shown > 0 && ticked == shown;
        let total = self.chosen().len();
        let label = match opened.check {
            Check::Waiting | Check::Running => "Checking what is available…".into(),
            _ if total > ticked => format!(
                "{ticked} of {shown} available selected, {} more not shown",
                total - ticked
            ),
            _ => format!("{ticked} of {shown} available selected"),
        };
        row![
            container(tick(
                all,
                (shown > 0).then_some(Message::ToggleShownEntries(!all))
            ))
            .padding(Padding::default().left(17)),
            text(label).size(13).style(style::muted_text),
            space::horizontal(),
            primary(
                format!("Install {}…", programs(total)),
                (total > 0).then_some(Message::Review)
            ),
        ]
        .spacing(14)
        .align_y(Alignment::Center)
        .into()
    }

    fn entry_row<'a>(
        &'a self,
        i: usize,
        entry: &'a Entry,
        installed: Option<bool>,
        manager: Option<Manager>,
    ) -> Element<'a, Message> {
        let source = entry.source();
        let checking = self
            .opened
            .as_ref()
            .is_some_and(|o| matches!(o.check, Check::Waiting | Check::Running));
        let (status, tone, reason) = match (installed, self.action(i)) {
            (Some(true), _) => ("Installed", Tone::Good, None),
            (_, Some(Action::Unavailable(reason))) => {
                (reason.label(), Tone::Problem, Some(reason.explain()))
            }
            (_, Some(_)) if self.replacement(i).is_some() => ("Replaced", Tone::Ready, None),
            (_, Some(_)) => ("Available", Tone::Ready, None),
            _ if checking => ("Checking…", Tone::Unknown, None),
            (Some(false), None) => ("Missing", Tone::Problem, None),
            (None, None) => ("Unknown", Tone::Unknown, None),
        };
        let info = Info {
            icon: self.icons.get(entry.technical_name()),
            name: &entry.name,
            technical_name: match self.replacement(i) {
                Some(found) => format!("{} → {}", entry.technical_name(), found.name),
                None => entry.technical_name().to_string(),
            },
            summary: &entry.summary,
            version: &entry.version,
            origin: origin(entry),
            source,
            source_label: match source {
                Source::Native => manager.map_or("package", Manager::label),
                Source::Flatpak => "Flatpak",
                Source::AppImage => "AppImage",
            },
            homepage: entry.homepage(),
        };
        let mut label = badge(status, style::status(tone));
        if self.replacement(i).is_some() && self.replaceable(i) {
            // The row itself ticks, so changing the choice needs its own place.
            label = button(label)
                .padding(0)
                .style(style::plain_row)
                .on_press(Message::Find(i))
                .into();
        }
        if let Some(mut reason) = reason {
            if self.replaceable(i) {
                reason.push_str(" Click to search for a replacement.");
            }
            label = tooltip(
                label,
                container(text(reason).size(12))
                    .padding([7, 10])
                    .max_width(300)
                    .style(style::dialog),
                tooltip::Position::Left,
            )
            .into();
        }
        let trailing = container(label).width(98).align_x(Alignment::End);
        let installable = self.installable(i);
        let replaceable = self.replaceable(i);
        let on_press = if installable {
            Some(Message::ToggleEntry(i))
        } else {
            replaceable.then_some(Message::Find(i))
        };
        let leading = if installable {
            tick(self.is_chosen(i), on_press.clone())
        } else if replaceable {
            icon(Icon::Search, 17.0, style::muted).into()
        } else {
            space::horizontal().width(17).into()
        };
        button(info_row(Some(leading), info, Some(trailing.into())))
            .padding(0)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(if on_press.is_some() {
                style::row
            } else {
                style::plain_row
            })
            .on_press_maybe(on_press)
            .into()
    }
}

fn nothing_open<'a>() -> Element<'a, Message> {
    container(
        column![
            icon(Icon::Open, 40.0, style::muted),
            text("Open a backup").size(17).font(BOLD),
            text("See which of its programs are missing here, and install them.")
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
