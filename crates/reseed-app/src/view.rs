//! The window: sources on the left, the list of programs on the right.

use iced::widget::{
    Space, button, center, column, container, image, responsive, row, scrollable, space, svg, text,
    text_input,
};
use iced::{Alignment, Element, Length, Padding, Size};
use reseed_core::model::{Origin, Program, Source};
use reseed_core::scan::ScanError;
use reseed_core::system::Manager;

use crate::app::{App, Item, LIST, Message, SEARCH, ScanState, index};
use crate::icons::{AppIcon, Icon, icon};
use crate::style::{self, BOLD};

/// Every row has the same height, so only the ones on screen have to be built.
const ROW: f32 = 58.0;
const ICON: f32 = 36.0;

impl App {
    pub fn view(&self) -> Element<'_, Message> {
        row![self.sidebar(), self.content()].into()
    }

    fn sidebar(&self) -> Element<'_, Message> {
        let logo = row![
            icon(Icon::Logo, 26.0, style::primary),
            text("Reseed").size(20).font(BOLD)
        ]
        .spacing(9)
        .align_y(Alignment::Center);

        let total = Source::ALL.iter().filter_map(|s| self.count(*s)).sum();
        let mut sources = column![self.nav(None, Some(total))].spacing(3);
        for source in Source::ALL {
            sources = sources.push(self.nav(Some(source), self.count(source)));
        }

        container(
            column![
                container(logo).padding(Padding::from([0, 8])),
                sources,
                space::vertical(),
                container(text(&self.system.name).size(12).style(style::muted_text))
                    .padding(Padding::from([0, 8])),
            ]
            .spacing(22),
        )
        .padding([20, 12])
        .width(230)
        .height(Length::Fill)
        .style(style::sidebar)
        .into()
    }

    fn nav(&self, source: Option<Source>, count: Option<usize>) -> Element<'_, Message> {
        let selected = self.filter == source;
        let symbol = match source {
            None => Icon::All,
            Some(Source::Native) => Icon::Native,
            Some(Source::Flatpak) => Icon::Flatpak,
            Some(Source::AppImage) => Icon::AppImage,
        };
        let state = source.map(|s| &self.scans[index(s)]);
        let count = match (count, state) {
            (_, Some(ScanState::Running)) => "…".into(),
            (Some(n), _) => n.to_string(),
            _ => "–".into(),
        };
        let content = row![
            icon(
                symbol,
                17.0,
                if selected {
                    style::primary
                } else {
                    style::muted
                }
            ),
            text(source.map_or("All sources", source_name)).size(14),
            space::horizontal(),
            text(count).size(12).style(style::muted_text),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        button(content)
            .padding([9, 10])
            .width(Length::Fill)
            .style(style::nav(selected))
            .on_press(Message::Filter(source))
            .into()
    }

    fn content(&self) -> Element<'_, Message> {
        let shown = self.visible.len();
        let subtitle = if self.scanning() {
            "Looking for installed programs…".to_string()
        } else {
            format!("{shown} {}", if shown == 1 { "entry" } else { "entries" })
        };
        let header = row![
            column![
                text("Installed programs").size(22).font(BOLD),
                text(subtitle).size(13).style(style::muted_text)
            ]
            .spacing(3),
            space::horizontal(),
            container(
                row![
                    segment("Apps", !self.all_packages, false),
                    segment("All packages", self.all_packages, true),
                ]
                .spacing(2)
            )
            .padding(3)
            .style(style::track),
            button(
                row![
                    icon(Icon::Refresh, 15.0, style::muted),
                    text("Rescan").size(14)
                ]
                .spacing(7)
                .align_y(Alignment::Center)
            )
            .padding([8, 13])
            .style(style::secondary)
            .on_press_maybe((!self.scanning()).then_some(Message::Rescan)),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        let search = row![
            icon(Icon::Search, 16.0, style::muted),
            text_input("Search by name, package or description", &self.query)
                .id(SEARCH)
                .on_input(Message::Search)
                .size(14)
                .padding([9, 12])
                .style(style::input),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        let mut page = column![header, search].spacing(16);
        for source in Source::ALL {
            page = page.push(self.problem(source));
        }
        container(page.push(self.list()))
            .padding(Padding::from([20, 24]))
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    /// Tells the user if a source could not be read.
    fn problem(&self, source: Source) -> Option<Element<'_, Message>> {
        let ScanState::Failed(error) = &self.scans[index(source)] else {
            return None;
        };
        let message = match error {
            // Nothing is wrong if Flatpak isn't used here.
            ScanError::NotInstalled if source != Source::Native => return None,
            ScanError::Unsupported(_) => format!("{error}. Flatpaks and AppImages still work."),
            _ => format!("{} could not be listed: {error}", source_name(source)),
        };
        Some(
            container(
                row![
                    icon(Icon::Alert, 16.0, style::warning),
                    text(message).size(13).width(Length::Fill)
                ]
                .spacing(9)
                .align_y(Alignment::Center),
            )
            .padding([9, 12])
            .style(style::notice)
            .into(),
        )
    }

    fn list(&self) -> Element<'_, Message> {
        if self.visible.is_empty() {
            let message = if self.scanning() {
                "Looking for installed programs…"
            } else if self.query.is_empty() {
                "Nothing installed from this source."
            } else {
                "No program matches your search."
            };
            return container(center(text(message).size(14).style(style::muted_text)))
                .style(style::card)
                .into();
        }
        container(responsive(|size| self.rows(size)))
            .padding(1)
            .style(style::card)
            .into()
    }

    /// Builds the rows on screen, with empty space in place of all others.
    fn rows(&self, size: Size) -> Element<'_, Message> {
        let total = self.visible.len();
        let (first, last) = window(self.scroll, size.height, total);
        let mut list = column![Space::new().height(first as f32 * ROW)];
        for at in &self.visible[first..last] {
            if let Some(item) = self.item(*at) {
                list = list.push(program_row(item, self.system.manager));
            }
        }
        scrollable(list.push(Space::new().height((total - last) as f32 * ROW)))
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
    }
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

fn segment(label: &str, selected: bool, all: bool) -> Element<'_, Message> {
    button(text(label).size(13))
        .padding([6, 12])
        .style(style::segment(selected))
        .on_press(Message::AllPackages(all))
        .into()
}

fn program_row(item: &Item, manager: Option<Manager>) -> Element<'_, Message> {
    let p = &item.program;
    let source = p.source();
    let technical = match &p.origin {
        Origin::AppImage { path, .. } => path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        _ => p.technical_name(),
    };
    let detail = match (p.summary.is_empty(), technical == p.name) {
        (true, _) => technical,
        (false, true) => p.summary.clone(),
        (false, false) => format!("{technical}  ·  {}", p.summary),
    };
    let label = match source {
        Source::Native => manager.map_or("package", Manager::label),
        Source::Flatpak => "Flatpak",
        Source::AppImage => "AppImage",
    };
    let one_line = text::Wrapping::None;

    let content = row![
        program_icon(item),
        line(
            column![
                text(&p.name).size(14).font(BOLD).wrapping(one_line),
                text(detail)
                    .size(12)
                    .wrapping(one_line)
                    .style(style::muted_text),
            ]
            .spacing(2)
        ),
        line(text(&p.version).size(12).wrapping(one_line)).width(120),
        line(
            text(origin(p))
                .size(12)
                .wrapping(one_line)
                .style(style::muted_text)
        )
        .width(180),
        container(
            container(text(label).size(11).font(BOLD))
                .padding([2, 8])
                .style(style::badge(source))
        )
        .width(76)
        .align_x(Alignment::End),
    ]
    .spacing(14)
    .align_y(Alignment::Center);

    column![
        container(content)
            .padding(Padding::from([0, 16]))
            .height(ROW - 1.0)
            .align_y(Alignment::Center),
        container(Space::new())
            .width(Length::Fill)
            .height(1)
            .style(style::divider),
    ]
    .into()
}

/// A single line that is cut off where its column ends.
fn line<'a>(content: impl Into<Element<'a, Message>>) -> container::Container<'a, Message> {
    container(content)
        .width(Length::Fill)
        .clip(true)
        .align_y(Alignment::Center)
}

fn program_icon(item: &Item) -> Element<'_, Message> {
    match &item.icon {
        Some(AppIcon::Vector(handle)) => svg(handle.clone()).width(ICON).height(ICON).into(),
        Some(AppIcon::Raster(handle)) => image(handle.clone()).width(ICON).height(ICON).into(),
        None => {
            let letter = item.program.name.chars().find(|c| c.is_alphanumeric());
            let letter = letter.unwrap_or('?').to_uppercase().to_string();
            container(text(letter).size(16).font(BOLD))
                .center(ICON)
                .style(style::letter(item.program.source()))
                .into()
        }
    }
}

/// Where the program can be installed from again.
fn origin(program: &Program) -> String {
    match &program.origin {
        Origin::Native { repo, .. } => repo.clone().unwrap_or_else(|| "local file".into()),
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

fn source_name(source: Source) -> &'static str {
    match source {
        Source::Native => "System packages",
        Source::Flatpak => "Flatpak",
        Source::AppImage => "AppImage",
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
