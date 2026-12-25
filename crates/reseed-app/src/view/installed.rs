//! Installed programs, to tick what goes into a backup.

use iced::widget::{button, checkbox, column, container, row, space, text};
use iced::{Alignment, Element, Length, Padding};
use reseed_core::model::{Origin, Program, Source};
use reseed_core::system::Manager;

use super::list::{Info, info_row, list};
use super::{page_frame, primary, programs, secondary, segments, title};
use crate::app::{App, Item, Message};
use crate::icons::Icon;
use crate::style;

impl App {
    pub(super) fn installed_page(&self) -> Element<'_, Message> {
        let scanning = self.scanning();
        let subtitle = if scanning {
            "Looking for installed programs…".to_string()
        } else {
            "Tick what you want to back up".to_string()
        };
        let header = row![
            title("Installed programs".into(), subtitle),
            segments([
                (
                    "Apps".into(),
                    !self.all_packages,
                    Message::AllPackages(false)
                ),
                (
                    "All packages".into(),
                    self.all_packages,
                    Message::AllPackages(true)
                ),
            ]),
            secondary(
                Icon::Refresh,
                "Rescan",
                (!scanning).then_some(Message::Rescan)
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        let empty = if scanning {
            "Looking for installed programs…"
        } else if self.query.is_empty() {
            "Nothing installed from this source."
        } else {
            "No program matches your search."
        };
        let rows = list(self.visible.len(), self.scroll, empty, |i| {
            self.item(self.visible[i])
                .map(|item| self.program_row(item))
        });
        let page = self.add_notices(column![header, self.search()]);
        page_frame(page.push(column![self.selection(), rows].spacing(10)))
    }

    /// Ticks everything shown, and starts the backup.
    fn selection(&self) -> Element<'_, Message> {
        let shown = self.visible.len();
        let ticked = self
            .shown()
            .filter(|i| self.is_selected(&i.program))
            .count();
        let all = shown > 0 && ticked == shown;
        let total = self.selected_count();
        let hidden = total - ticked;
        let label = if hidden > 0 {
            format!("{ticked} of {shown} shown selected, {hidden} more not shown")
        } else {
            format!("{ticked} of {shown} selected")
        };
        row![
            // Lines up with the ticks in the list.
            container(tick(all, (shown > 0).then_some(Message::ToggleShown(!all))))
                .padding(Padding::default().left(17)),
            text(label).size(13).style(style::muted_text),
            space::horizontal(),
            primary(
                format!("Back up {}…", programs(total)),
                (total > 0 && !self.scanning()).then_some(Message::NewBackup),
            ),
        ]
        .spacing(14)
        .align_y(Alignment::Center)
        .into()
    }

    fn program_row<'a>(&'a self, item: &'a Item) -> Element<'a, Message> {
        let p = &item.program;
        let source = p.source();
        let technical_name = match &p.origin {
            Origin::AppImage { path, .. } => {
                let file = path.file_name().unwrap_or_default();
                file.to_string_lossy().into_owned()
            }
            _ => p.technical_name(),
        };
        let toggle = Message::Toggle(p.key());
        let info = Info {
            icon: item.icon.as_ref(),
            name: &p.name,
            technical_name,
            summary: &p.summary,
            version: &p.version,
            origin: origin(p),
            source,
            source_label: match source {
                Source::Native => self.system.manager.map_or("package", Manager::label),
                Source::Flatpak => "Flatpak",
                Source::AppImage => "AppImage",
            },
            homepage: p.homepage(&self.config.appimage_links),
        };
        let leading = tick(self.is_selected(p), Some(toggle.clone()));
        button(info_row(Some(leading), info, None))
            .padding(0)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(style::row)
            .on_press(toggle)
            .into()
    }
}

pub(super) fn tick<'a>(on: bool, message: Option<Message>) -> Element<'a, Message> {
    checkbox(on)
        .size(17)
        .style(style::tick)
        .on_toggle_maybe(message.map(|m| move |_| m.clone()))
        .into()
}

/// Where the program can be installed from again.
fn origin(program: &Program) -> String {
    match &program.origin {
        Origin::Native { repo, .. } => repo.clone().unwrap_or_else(|| "local file".into()),
        Origin::Flatpak {
            remote_url: None, ..
        } => "local file".into(),
        Origin::Flatpak {
            remote,
            installation,
            ..
        } => format!("{remote} ({installation})"),
        Origin::AppImage {
            update_info: Some(_),
            ..
        } => "has download source".into(),
        Origin::AppImage { .. } => "no download source".into(),
    }
}
