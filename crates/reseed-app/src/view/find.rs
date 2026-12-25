//! Searching a package to install instead of one that this system doesn't have.

use iced::widget::{
    Column, button, center, column, container, row, scrollable, space, text, text_input,
};
use iced::{Alignment, Element, Length, Padding};

use super::dialog::{cancel, hint};
use super::primary;
use crate::app::{App, FIND, Find, Message, Results};
use crate::style::{self, BOLD};

impl App {
    pub(super) fn find_replacement<'a>(&'a self, find: &'a Find) -> Element<'a, Message> {
        let (name, package) = self.entry(find.entry).map_or(("", ""), |(entry, _)| {
            (entry.name.as_str(), entry.technical_name())
        });
        let search = row![
            text_input("Package name", &find.query)
                .id(FIND)
                .on_input(Message::FindInput)
                .on_submit(Message::FindNow)
                .size(14)
                .padding([8, 11])
                .style(style::input),
            primary("Search".into(), Some(Message::FindNow)),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        let note = |content: String| -> Element<'a, Message> {
            center(text(content).size(13).style(style::muted_text)).into()
        };
        let results = match &find.results {
            Results::Searching => note("Searching…".into()),
            Results::Failed(reason) => note(reason.clone()),
            Results::Done(found) if found.is_empty() => {
                note("Nothing found. Try a shorter name.".into())
            }
            Results::Done(found) => {
                let rows = found.iter().map(|f| {
                    let summary = (!f.summary.is_empty())
                        .then(|| text(&f.summary).size(12).style(style::muted_text));
                    button(
                        column![text(&f.name).size(14).font(BOLD)]
                            .push(summary)
                            .spacing(2),
                    )
                    .padding([7, 12])
                    .width(Length::Fill)
                    .style(style::row)
                    .on_press(Message::Replace(f.clone()))
                    .into()
                });
                scrollable(Column::with_children(rows).padding(Padding::default().right(10)))
                    .style(style::scrollbar)
                    .width(Length::Fill)
                    .into()
            }
        };

        let buttons = row![space::horizontal()]
            .push(
                self.replacement(find.entry)
                    .map(|_| close_with("Don't replace", Message::KeepOriginal)),
            )
            .push(cancel());
        column![
            text(format!("Find a replacement for {name}"))
                .size(18)
                .font(BOLD),
            hint(format!(
                "The package {package} can't be installed here. Pick one to install instead."
            )),
            search,
            container(results)
                .height(300)
                .padding(1)
                .style(style::terminal),
            buttons.spacing(10),
        ]
        .spacing(14)
        .into()
    }
}

fn close_with<'a>(label: &'a str, message: Message) -> Element<'a, Message> {
    button(text(label).size(14))
        .padding([8, 15])
        .style(style::secondary)
        .on_press(message)
        .into()
}
