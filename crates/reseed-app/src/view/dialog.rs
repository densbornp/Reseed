//! Options for a new backup, and its progress.

use iced::widget::{
    button, checkbox, column, container, progress_bar, row, scrollable, space, text, text_input,
};
use iced::{Alignment, Element, Length, Padding};
use reseed_core::model::{Origin, Source};

use super::{primary, programs, source_name};
use crate::app::{App, Dialog, Message, link_ok};
use crate::style::{self, BOLD};

impl App {
    pub(super) fn dialog<'a>(&'a self, dialog: &'a Dialog) -> Element<'a, Message> {
        let content = match dialog {
            Dialog::Options {
                include_files,
                links,
            } => self.options(*include_files, links),
            Dialog::Saving(progress) => column![
                text("Saving the backup").size(18).font(BOLD),
                progress_bar(0.0..=1.0, progress.fraction())
                    .girth(8)
                    .style(style::progress),
                row![
                    text(if progress.is_cancelled() {
                        "Cancelling…"
                    } else {
                        "Reading AppImages…"
                    })
                    .size(13)
                    .style(style::muted_text),
                    space::horizontal(),
                    cancel(),
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(18)
            .into(),
            Dialog::ShellRemoval => self.shell_removal_dialog(),
            Dialog::Review { steps, job, .. } => self.review_steps(steps, *job),
            Dialog::Installing(install) => self.installation(install),
            Dialog::Find(find) => self.find_replacement(find),
            Dialog::Update(updating) => updating.view(&self.theme()),
        };
        let width = match dialog {
            Dialog::Options { .. }
            | Dialog::Saving(_)
            | Dialog::Find(_)
            | Dialog::Update(_)
            | Dialog::ShellRemoval => 560,
            Dialog::Review { .. } | Dialog::Installing(_) => 720,
        };
        container(content)
            .padding(22)
            .max_width(width)
            .style(style::dialog)
            .into()
    }

    fn options<'a>(
        &'a self,
        include_files: bool,
        links: &'a [(std::path::PathBuf, String, String)],
    ) -> Element<'a, Message> {
        let mut counts = [0; 3];
        let mut appimage_size = 0;
        // AppImages have their own section below.
        let mut local_files = 0;
        for p in self.selected_programs() {
            counts[crate::app::index(p.source())] += 1;
            match &p.origin {
                Origin::AppImage { size, .. } => appimage_size += size,
                _ if !p.has_source() => local_files += 1,
                _ => {}
            }
        }
        let summary: Vec<String> = Source::ALL
            .iter()
            .zip(counts)
            .filter(|(_, n)| *n > 0)
            .map(|(s, n)| format!("{n} {}", source_name(*s)))
            .collect();

        let mut content = column![
            column![
                text(format!("Back up {}", programs(counts.iter().sum())))
                    .size(18)
                    .font(BOLD),
                text(summary.join("  ·  "))
                    .size(13)
                    .style(style::muted_text),
            ]
            .spacing(4)
        ]
        .spacing(18);

        if local_files > 0 {
            content = content.push(hint(format!(
                "{} came from a local file or an unknown place. They will be on the list, \
                 but you may have to download them by hand later.",
                programs(local_files)
            )));
        }
        if appimage_size > 0 {
            content = content.push(
                checkbox(include_files)
                    .label(format!(
                        "Include the AppImage files ({})",
                        size(appimage_size)
                    ))
                    .size(17)
                    .text_size(14)
                    .spacing(10)
                    .style(style::tick)
                    .on_toggle(Message::IncludeFiles),
            );
        }
        // Files in the backup need no link.
        if !include_files && !links.is_empty() {
            let rows = links.iter().enumerate().map(|(i, (_, name, link))| {
                let look = if link_ok(link) {
                    style::input
                } else {
                    style::invalid_input
                };
                row![
                    text(name).size(13).width(150),
                    text_input("https://…", link)
                        .on_input(move |t| Message::Link(i, t))
                        .size(13)
                        .padding([6, 9])
                        .style(look),
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .into()
            });
            let rows = iced::widget::Column::with_children(rows)
                .spacing(7)
                .padding(Padding::default().right(14));
            content = content.push(
                column![
                    text("Download links (optional)").size(14).font(BOLD),
                    hint(format!(
                        "{} without a known download source. Add a link to find them again.",
                        if links.len() == 1 {
                            "1 AppImage".into()
                        } else {
                            format!("{} AppImages", links.len())
                        }
                    )),
                    container(scrollable(rows).style(style::scrollbar)).max_height(230),
                ]
                .spacing(9),
            );
        }
        let ready = self.links_valid();
        content
            .push(
                row![
                    space::horizontal(),
                    cancel(),
                    primary("Save…".into(), ready.then_some(Message::ChooseTarget)),
                ]
                .spacing(10),
            )
            .into()
    }
}

pub(super) fn hint<'a>(content: String) -> Element<'a, Message> {
    text(content)
        .size(13)
        .width(Length::Fill)
        .style(style::muted_text)
        .into()
}

pub(super) fn cancel<'a>() -> Element<'a, Message> {
    close("Cancel")
}

pub(super) fn close<'a>(label: &'a str) -> Element<'a, Message> {
    button(text(label).size(14))
        .padding([8, 15])
        .style(style::secondary)
        .on_press(Message::CloseDialog)
        .into()
}

fn size(bytes: u64) -> String {
    let mb = bytes as f64 / 1e6;
    if mb < 1000.0 {
        format!("{mb:.0} MB")
    } else {
        format!("{:.1} GB", mb / 1000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::size;

    #[test]
    fn sizes_are_readable() {
        assert_eq!(size(19_728_888), "20 MB");
        assert_eq!(size(6_900_000_000), "6.9 GB");
    }
}
