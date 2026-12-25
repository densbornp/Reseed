//! Themes and the look of all widgets. Views only use these, never raw colours.

use iced::theme::{Mode, Palette};
use iced::widget::{button, container, scrollable, text, text_input};
use iced::{Background, Border, Color, Font, Shadow, Theme, Vector, color, font};
use reseed_core::model::Source;

pub const RADIUS: f32 = 10.0;
pub const RADIUS_SM: f32 = 7.0;

pub const BOLD: Font = Font {
    weight: font::Weight::Semibold,
    ..Font::DEFAULT
};

const LIGHT: Palette = Palette {
    background: color!(0xf7f9f7),
    text: color!(0x1b241f),
    primary: color!(0x1c8a55),
    success: color!(0x1f883d),
    warning: color!(0xb57a00),
    danger: color!(0xcf222e),
};

const DARK: Palette = Palette {
    background: color!(0x141816),
    text: color!(0xe2e9e5),
    primary: color!(0x45c484),
    success: color!(0x3fb950),
    warning: color!(0xd29922),
    danger: color!(0xf85149),
};

pub fn theme(mode: Mode) -> Theme {
    match mode {
        Mode::Dark => Theme::custom("Reseed Dark", DARK),
        _ => Theme::custom("Reseed Light", LIGHT),
    }
}

// ---- colours ----------------------------------------------------------------

fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

fn is_dark(theme: &Theme) -> bool {
    theme.extended_palette().is_dark
}

pub fn muted(theme: &Theme) -> Color {
    let p = theme.palette();
    mix(p.text, p.background, 0.38)
}

pub fn primary(theme: &Theme) -> Color {
    theme.palette().primary
}

pub fn warning(theme: &Theme) -> Color {
    theme.palette().warning
}

pub fn line(theme: &Theme) -> Color {
    let p = theme.palette();
    let strength = if is_dark(theme) { 0.13 } else { 0.11 };
    mix(p.background, p.text, strength)
}

fn raised(theme: &Theme) -> Color {
    let p = theme.palette();
    if is_dark(theme) {
        mix(p.background, p.text, 0.045)
    } else {
        Color::WHITE
    }
}

fn sunken(theme: &Theme) -> Color {
    let p = theme.palette();
    if is_dark(theme) {
        mix(p.background, Color::BLACK, 0.22)
    } else {
        mix(p.background, p.text, 0.035)
    }
}

/// Each source has its own colour, for its badges.
fn source_color(source: Source) -> Color {
    match source {
        Source::Native => color!(0x3b82f6),
        Source::Flatpak => color!(0x8b5cf6),
        Source::AppImage => color!(0xe0761a),
    }
}

/// `color`, shifted to be readable on a tint of itself.
fn readable(theme: &Theme, color: Color) -> Color {
    if is_dark(theme) {
        mix(color, Color::WHITE, 0.35)
    } else {
        mix(color, Color::BLACK, 0.28)
    }
}

// ---- text and containers ----------------------------------------------------

pub fn muted_text(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(muted(theme)),
    }
}

pub fn sidebar(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(sunken(theme).into()),
        ..Default::default()
    }
}

pub fn card(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(raised(theme).into()),
        border: Border {
            color: line(theme),
            width: 1.0,
            radius: RADIUS.into(),
        },
        ..Default::default()
    }
}

pub fn divider(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(line(theme).into()),
        ..Default::default()
    }
}

/// Background of the Apps / All packages switch.
pub fn track(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(alpha(theme.palette().text, 0.06).into()),
        border: Border {
            radius: RADIUS.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn tinted_box(theme: &Theme, color: Color, radius: f32) -> container::Style {
    container::Style {
        background: Some(alpha(color, if is_dark(theme) { 0.18 } else { 0.12 }).into()),
        text_color: Some(readable(theme, color)),
        border: Border {
            radius: radius.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub fn badge(source: Source) -> impl Fn(&Theme) -> container::Style {
    move |theme| tinted_box(theme, source_color(source), 999.0)
}

/// Stands in for a missing program icon.
pub fn letter(source: Source) -> impl Fn(&Theme) -> container::Style {
    move |theme| tinted_box(theme, source_color(source), RADIUS_SM)
}

pub fn notice(theme: &Theme) -> container::Style {
    container::Style {
        text_color: Some(theme.palette().text),
        ..tinted_box(theme, theme.palette().warning, RADIUS_SM)
    }
}

// ---- controls ---------------------------------------------------------------

fn base_button(bg: Option<Color>, text: Color, border: Color) -> button::Style {
    button::Style {
        background: bg.map(Background::Color),
        text_color: text,
        border: Border {
            color: border,
            width: if border.a > 0.0 { 1.0 } else { 0.0 },
            radius: RADIUS_SM.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn secondary(theme: &Theme, status: button::Status) -> button::Style {
    let text = theme.palette().text;
    let bg = match status {
        button::Status::Hovered => mix(raised(theme), text, 0.06),
        button::Status::Pressed => mix(raised(theme), text, 0.1),
        _ => raised(theme),
    };
    let fg = match status {
        button::Status::Disabled => muted(theme),
        _ => text,
    };
    base_button(Some(bg), fg, line(theme))
}

pub fn nav(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let p = theme.palette();
        let bg = match (selected, status) {
            (true, _) => Some(alpha(p.primary, 0.16)),
            (false, button::Status::Hovered) => Some(alpha(p.text, 0.06)),
            (false, button::Status::Pressed) => Some(alpha(p.text, 0.1)),
            _ => None,
        };
        base_button(bg, p.text, Color::TRANSPARENT)
    }
}

pub fn segment(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let text = theme.palette().text;
        if !selected {
            let hovered = status == button::Status::Hovered;
            let fg = if hovered { text } else { muted(theme) };
            return base_button(None, fg, Color::TRANSPARENT);
        }
        button::Style {
            shadow: Shadow {
                color: alpha(Color::BLACK, 0.08),
                offset: Vector::new(0.0, 1.0),
                blur_radius: 2.0,
            },
            ..base_button(Some(raised(theme)), text, line(theme))
        }
    }
}

pub fn input(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let p = theme.palette();
    let border = match status {
        text_input::Status::Focused { .. } => p.primary,
        text_input::Status::Hovered => mix(line(theme), p.text, 0.2),
        _ => line(theme),
    };
    text_input::Style {
        background: raised(theme).into(),
        border: Border {
            color: border,
            width: 1.0,
            radius: RADIUS_SM.into(),
        },
        icon: muted(theme),
        placeholder: muted(theme),
        value: p.text,
        selection: alpha(p.primary, 0.35),
    }
}

/// Slim scrollbar without a visible rail.
pub fn scrollbar(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let mut style = scrollable::default(theme, status);
    let thumb = match status {
        scrollable::Status::Active { .. } => alpha(theme.palette().text, 0.2),
        scrollable::Status::Hovered { .. } => alpha(theme.palette().text, 0.35),
        scrollable::Status::Dragged { .. } => theme.palette().primary,
    };
    style.vertical_rail.background = None;
    style.vertical_rail.scroller.background = thumb.into();
    style.vertical_rail.scroller.border.radius = 4.0.into();
    style
}
