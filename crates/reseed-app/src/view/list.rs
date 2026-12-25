//! The list used by both pages. Every row has the same height, so only the ones on
//! screen have to be built.

use iced::widget::{
    Space, button, center, column, container, image, responsive, row, scrollable, svg, text,
    tooltip,
};
use iced::{Alignment, Element, Length, Padding};
use reseed_core::model::Source;

use crate::app::{LIST, Message};
use crate::icons::{AppIcon, Icon, icon};
use crate::style::{self, BOLD};

const ROW: f32 = 58.0;
const ICON: f32 = 36.0;

/// The part of a row that looks the same for installed programs and backup entries.
pub struct Info<'a> {
    pub icon: Option<&'a AppIcon>,
    pub name: &'a str,
    pub technical_name: String,
    pub summary: &'a str,
    pub version: &'a str,
    pub origin: String,
    pub source: Source,
    pub source_label: &'a str,
    /// Web page of the project.
    pub homepage: Option<String>,
}

/// `build` creates the row at a position; `empty` is shown if there are none.
pub fn list<'a>(
    total: usize,
    scroll: f32,
    empty: &'a str,
    build: impl Fn(usize) -> Option<Element<'a, Message>> + 'a,
) -> Element<'a, Message> {
    if total == 0 {
        return container(center(text(empty).size(14).style(style::muted_text)))
            .style(style::card)
            .into();
    }
    container(responsive(move |size| {
        let (first, last) = window(scroll, size.height, total);
        // Empty space takes the place of all rows that are not on screen.
        let mut rows = column![Space::new().height(first as f32 * ROW)];
        for i in first..last {
            rows = rows.push(build(i).map(|content| {
                column![
                    container(content).height(ROW - 1.0),
                    container(Space::new())
                        .width(Length::Fill)
                        .height(1)
                        .style(style::divider),
                ]
            }));
        }
        scrollable(rows.push(Space::new().height((total - last) as f32 * ROW)))
            .id(LIST)
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::new()
                    .width(7)
                    .scroller_width(7)
                    .margin(2),
            ))
            .style(style::scrollbar)
            .on_scroll(|v| Message::Scrolled(v.absolute_offset().y))
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }))
    .padding(1)
    .style(style::card)
    .into()
}

/// Which rows are on screen, plus a few on either side.
fn window(scroll: f32, height: f32, total: usize) -> (usize, usize) {
    const EXTRA: usize = 4;
    let on_screen = (height / ROW).ceil() as usize + 1;
    // The list may have become shorter since the last scroll event.
    let first = ((scroll.max(0.0) / ROW) as usize).min(total.saturating_sub(on_screen));
    (
        first.saturating_sub(EXTRA),
        (first + on_screen + EXTRA).min(total),
    )
}

/// Lays out one row between an optional leading and trailing element.
pub fn info_row<'a>(
    leading: Option<Element<'a, Message>>,
    info: Info<'a>,
    trailing: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let detail = match (info.summary.is_empty(), info.technical_name == info.name) {
        (true, _) => info.technical_name,
        (false, true) => info.summary.to_string(),
        (false, false) => format!("{}  ·  {}", info.technical_name, info.summary),
    };
    let one_line = text::Wrapping::None;
    let content = row![]
        .push(leading)
        .push(program_icon(info.icon, info.name, info.source))
        .push(line(
            column![
                text(info.name).size(14).font(BOLD).wrapping(one_line),
                text(detail)
                    .size(12)
                    .wrapping(one_line)
                    .style(style::muted_text),
            ]
            .spacing(2),
        ))
        .push(line(text(info.version).size(12).wrapping(one_line)).width(110))
        .push(
            line(
                text(info.origin)
                    .size(12)
                    .wrapping(one_line)
                    .style(style::muted_text),
            )
            .width(172),
        )
        .push(container(info.homepage.map(link)).width(24))
        .push(
            container(badge(info.source_label, style::badge(info.source)))
                .width(76)
                .align_x(Alignment::End),
        )
        .push(trailing);
    container(content.spacing(14).align_y(Alignment::Center))
        .padding(Padding::from([0, 16]))
        .center_y(Length::Fill)
        .into()
}

/// Opens a web page. The address is shown first, because it can come from a backup that
/// somebody else made.
fn link<'a>(url: String) -> Element<'a, Message> {
    let address = text(url.clone())
        .size(12)
        .wrapping(text::Wrapping::WordOrGlyph);
    tooltip(
        button(icon(Icon::Link, 15.0, style::muted))
            .padding(4)
            .style(style::nav(false))
            .on_press(Message::Browse(url)),
        container(address)
            .padding([7, 10])
            .max_width(420)
            .style(style::dialog),
        tooltip::Position::Left,
    )
    .into()
}

pub fn badge<'a>(
    label: &'a str,
    look: impl Fn(&iced::Theme) -> container::Style + 'a,
) -> Element<'a, Message> {
    container(text(label).size(11).font(BOLD))
        .padding([2, 8])
        .style(look)
        .into()
}

/// A single line that is cut off where its column ends.
fn line<'a>(content: impl Into<Element<'a, Message>>) -> container::Container<'a, Message> {
    container(content)
        .width(Length::Fill)
        .clip(true)
        .align_y(Alignment::Center)
}

fn program_icon<'a>(icon: Option<&'a AppIcon>, name: &str, source: Source) -> Element<'a, Message> {
    match icon {
        Some(AppIcon::Vector(handle)) => svg(handle.clone()).width(ICON).height(ICON).into(),
        Some(AppIcon::Raster(handle)) => image(handle.clone()).width(ICON).height(ICON).into(),
        None => {
            let letter = name.chars().find(|c| c.is_alphanumeric());
            let letter = letter.unwrap_or('?').to_uppercase().to_string();
            container(text(letter).size(16).font(BOLD))
                .center(ICON)
                .style(style::letter(source))
                .into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_only_the_rows_on_screen() {
        assert_eq!(window(0.0, 580.0, 900), (0, 15));
        assert_eq!(window(ROW * 100.0, 580.0, 900), (96, 115));
        assert_eq!(window(ROW * 890.0, 580.0, 900).1, 900);
        // Scrolled far down, then the list shrank.
        assert_eq!(window(ROW * 800.0, 580.0, 3), (0, 3));
        assert_eq!(window(0.0, 580.0, 0), (0, 0));
    }
}
