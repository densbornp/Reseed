//! Updating Reseed itself.

use iced::widget::{
    Column, column, container, markdown, progress_bar, row, scrollable, space, text,
};
use iced::{Alignment, Element, Length, Padding, Theme};
use reseed_core::update::{Kind, page};

use super::dialog::{cancel, close, hint};
use super::{primary, secondary};
use crate::app::{Message, UpdateState, Updating};
use crate::icons::Icon;
use crate::style::{self, BOLD};

impl Updating {
    pub(super) fn view(&self, theme: &Theme) -> Element<'_, Message> {
        let version = &self.update.version;
        let title = match self.state {
            UpdateState::Ready => format!("Update to Reseed {version}"),
            UpdateState::Running(..) => format!("Updating to Reseed {version}"),
            UpdateState::Done => format!("Reseed {version} is installed"),
            UpdateState::Failed(_) => "The update did not work".into(),
        };
        let content = column![text(title).size(18).font(BOLD)].spacing(16);
        match &self.state {
            UpdateState::Ready => {
                let how = match &self.update.kind {
                    None => "This copy of Reseed can't update itself. You find the new version on \
                             its web page."
                        .into(),
                    Some(Kind::AppImage(path)) => {
                        format!(
                            "It is downloaded from GitHub and replaces {}.",
                            path.display()
                        )
                    }
                    _ => "It is downloaded from GitHub and installed with your package manager. \
                          Your system will ask for your password."
                        .into(),
                };
                let go = if self.update.kind.is_some() {
                    primary("Update".into(), Some(Message::InstallUpdate))
                } else {
                    let page = page(version);
                    primary("Open web page".into(), Some(Message::Browse(page)))
                };
                content.push(self.changes(theme)).push(hint(how)).push(
                    row![space::horizontal(), cancel(), go]
                        .spacing(10)
                        .align_y(Alignment::Center),
                )
            }
            UpdateState::Running(progress, stop) => {
                let installing = *progress >= 1.0;
                let status = if installing {
                    "Installing…"
                } else if stop.is_requested() {
                    "Stopping…"
                } else {
                    "Downloading…"
                };
                let stoppable = !installing && !stop.is_requested();
                content
                    .push(
                        progress_bar(0.0..=1.0, *progress)
                            .girth(8)
                            .style(style::progress),
                    )
                    .push(
                        row![
                            text(status).size(13).style(style::muted_text),
                            space::horizontal()
                        ]
                        .push(stoppable.then(cancel))
                        .align_y(Alignment::Center),
                    )
            }
            UpdateState::Done => content
                .push(hint("Restart Reseed to use the new version.".into()))
                .push(
                    row![
                        space::horizontal(),
                        close("Later"),
                        primary("Restart now".into(), Some(Message::Restart))
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                ),
            UpdateState::Failed(reason) => content.push(hint(reason.clone())).push(
                row![
                    secondary(
                        Icon::Link,
                        "Download by hand",
                        Some(Message::Browse(page(version)))
                    ),
                    space::horizontal(),
                    close("Close"),
                    primary("Try again".into(), Some(Message::InstallUpdate))
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            ),
        }
        .into()
    }

    /// What is new, with a heading per version if there are several.
    fn changes(&self, theme: &Theme) -> Option<Element<'_, Message>> {
        let palette = theme.palette();
        let mut look = markdown::Style::from_palette(palette);
        look.inline_code_color = palette.text;
        look.inline_code_highlight.background = style::muted(theme).scale_alpha(0.18).into();
        let look = markdown::Settings::with_text_size(13, look);

        let several = self.notes.len() > 1;
        let parts = self.notes.iter().map(|(version, content)| {
            let heading = several.then(|| text(format!("Version {version}")).size(14).font(BOLD));
            let content = markdown::view(content.items(), look).map(Message::NotesLink);
            column![].push(heading).push(content).spacing(8).into()
        });
        let list = Column::with_children(parts)
            .spacing(18)
            .padding(Padding::default().right(14));
        let list = scrollable(list).style(style::scrollbar).width(Length::Fill);
        (!self.notes.is_empty()).then(|| container(list).max_height(320).into())
    }
}
