//! Updating Reseed itself.

use iced::widget::{column, progress_bar, row, space, text};
use iced::{Alignment, Element};
use reseed_core::update::{Kind, page};

use super::dialog::{cancel, close, hint};
use super::{primary, secondary};
use crate::app::{Message, UpdateState, Updating};
use crate::icons::Icon;
use crate::style::{self, BOLD};

impl Updating {
    pub(super) fn view(&self) -> Element<'_, Message> {
        let version = &self.update.version;
        let news = secondary(
            Icon::Link,
            "What's new",
            Some(Message::Browse(page(version))),
        );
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
                content.push(hint(how)).push(
                    row![
                        news,
                        space::horizontal(),
                        cancel(),
                        primary("Update".into(), Some(Message::InstallUpdate))
                    ]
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
                        news,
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
}
