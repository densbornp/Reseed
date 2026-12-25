//! Reviewing and watching an installation.

use iced::widget::{Column, column, container, progress_bar, row, scrollable, space, text};
use iced::{Alignment, Element, Font, Length, Padding};
use reseed_core::restore::Step;

use super::dialog::{cancel, close, hint};
use super::{primary, programs};
use crate::app::{App, Install, Job, Message, StepState};
use crate::icons::{Icon, icon};
use crate::style::{self, BOLD};

impl App {
    /// Shows exactly what is going to happen.
    pub(super) fn review_steps<'a>(&'a self, steps: &'a [Step], job: Job) -> Element<'a, Message> {
        let needs_password = steps.iter().any(Step::needs_password);
        let list = Column::with_children(steps.iter().map(|step| {
            column![
                text(&step.title).size(14).font(BOLD),
                container(
                    text(step.describe())
                        .size(12)
                        .font(Font::MONOSPACE)
                        .wrapping(text::Wrapping::WordOrGlyph)
                )
                .padding([7, 10])
                .width(Length::Fill)
                .style(style::terminal),
            ]
            .push(step.note().map(|n| hint(n.into())))
            .spacing(6)
            .into()
        }))
        .spacing(14)
        .padding(Padding::default().right(14));

        let removal = job == Job::ShellRemoval;
        let heading = if removal {
            "Review the removal"
        } else {
            "Review the installation"
        };
        let mut content = column![
            text(heading).size(18).font(BOLD),
            hint("Reseed will do the following, one after the other:".into()),
            container(scrollable(list).style(style::scrollbar)).max_height(380),
        ]
        .spacing(14);
        if needs_password {
            content = content.push(hint(
                match job {
                    Job::ShellSetup => "Your system will ask for your password for the first step.",
                    Job::ShellRemoval => {
                        "Your system will ask for your password for the last step."
                    }
                    Job::Restore => {
                        "Your system will ask for your password to install system packages."
                    }
                }
                .into(),
            ));
        }
        content
            .push(
                row![
                    space::horizontal(),
                    cancel(),
                    primary(
                        if removal { "Remove" } else { "Install" }.into(),
                        Some(Message::Install)
                    )
                ]
                .spacing(10),
            )
            .into()
    }

    pub(super) fn installation<'a>(&'a self, install: &'a Install) -> Element<'a, Message> {
        let verified = install.finished && self.verified();
        let missing = if verified {
            self.still_missing()
        } else {
            Vec::new()
        };
        let removal = install.job == Job::ShellRemoval;
        let shell = install.job != Job::Restore;
        let title = match (install.finished, verified, missing.len()) {
            (true, true, _) if shell => match install.failed() {
                0 if removal => "The chosen parts are removed".into(),
                0 => "Your shell is set up".into(),
                1 => "One step did not work".into(),
                n => format!("{n} steps did not work"),
            },
            (false, ..) if removal => "Removing…".to_string(),
            (false, ..) => "Installing…".to_string(),
            (true, false, _) => "Checking the result…".into(),
            (true, true, 0) => "Everything is installed".into(),
            (true, true, n) => format!("{} could not be installed", programs(n)),
        };

        let steps = Column::with_children(install.steps.iter().map(|(step, state)| {
            let symbol = match state {
                StepState::Waiting => icon(Icon::Dot, 15.0, style::muted),
                StepState::Running => icon(Icon::Refresh, 15.0, style::primary),
                StepState::Done => icon(Icon::Check, 15.0, style::success),
                StepState::Failed(_) => icon(Icon::Close, 15.0, style::danger),
            };
            let error = match state {
                StepState::Failed(reason) => Some(text(reason).size(12).style(style::muted_text)),
                _ => None,
            };
            row![
                symbol,
                column![text(&step.title).size(13)]
                    .push(error)
                    .spacing(2)
                    .width(Length::Fill)
            ]
            .spacing(9)
            .into()
        }))
        .spacing(8)
        .padding(Padding::default().right(14));

        let log = Column::with_children(
            install
                .log
                .iter()
                .map(|line| text(line).size(11).font(Font::MONOSPACE).into()),
        )
        .width(Length::Fill)
        .padding([8, 10]);

        let mut content = column![
            text(title).size(18).font(BOLD),
            progress_bar(0.0..=1.0, install.progress())
                .girth(8)
                .style(style::progress),
            container(scrollable(steps).style(style::scrollbar)).max_height(180),
            container(
                scrollable(log)
                    .anchor_bottom()
                    .height(Length::Fill)
                    .style(style::scrollbar)
            )
            .height(190)
            .style(style::terminal),
        ]
        .spacing(14);
        if !missing.is_empty() {
            let names: Vec<&str> = missing
                .iter()
                .filter_map(|i| Some(self.entry(*i)?.0.name.as_str()))
                .collect();
            content = content.push(hint(format!("Still missing: {}", names.join(", "))));
        }

        if verified && shell && install.failed() == 0 {
            content = content.push(hint(
                if removal {
                    "If your default shell has changed, log out and in again before you open a \
                     new terminal. If you removed the font of your terminal, choose another one \
                     in its settings."
                } else {
                    "New terminals use it. If zsh has just become your default shell, log out and \
                     in again first. Choose a new font in the settings of your terminal."
                }
                .into(),
            ));
        }

        if verified && removal && install.failed() > 0 {
            content = content.push(hint(
                "The lines above show the reason. For example, zsh stays if another package \
                 needs it."
                    .into(),
            ));
        }

        let buttons = if !install.finished {
            let stopping = install.stop.is_requested();
            row![
                text(if stopping {
                    "Stopping. System packages that are being installed are finished first."
                } else {
                    ""
                })
                .size(13)
                .width(Length::Fill)
                .style(style::muted_text)
            ]
            .push((!stopping).then(|| close("Stop")))
        } else {
            // What became unavailable meanwhile can't be tried again.
            let retry = missing.iter().any(|i| self.installable(*i))
                || (verified
                    && match install.job {
                        Job::Restore => false,
                        Job::ShellSetup => !self.shell_steps().is_empty(),
                        Job::ShellRemoval => !self.shell_removal().is_empty(),
                    });
            row![space::horizontal()]
                .push(retry.then(|| primary("Retry…".into(), Some(Message::Retry))))
                .push(close("Close"))
        };
        content
            .push(buttons.spacing(10).align_y(Alignment::Center))
            .into()
    }
}
