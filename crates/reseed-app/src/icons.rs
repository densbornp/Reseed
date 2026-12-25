//! Interface icons (24×24 line drawings, tinted to fit the theme) and the icons of
//! installed programs.

use std::path::Path;

use iced::widget::{Svg, image, svg};
use iced::{Color, Length, Theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Logo,
    All,
    Native,
    Flatpak,
    AppImage,
    Search,
    Refresh,
    Alert,
    Open,
    Restore,
    Check,
    Close,
    Dot,
    Settings,
    Link,
    Terminal,
    Trash,
}

impl Icon {
    const fn path(self) -> &'static str {
        match self {
            Self::Logo => {
                r#"<path d="M12 21v-9"/><path d="M12 13c0-4.5 3-7.5 8-8 0 5-3 8-8 8z"/><path d="M12 16c0-3.300-2.500-5.500-7-6 0 4 2.500 6 7 6z"/><path d="M7 21h10"/>"#
            }
            Self::All => {
                r#"<rect x="4" y="4" width="6.500" height="6.500" rx="1.500"/><rect x="13.500" y="4" width="6.500" height="6.500" rx="1.500"/><rect x="4" y="13.500" width="6.500" height="6.500" rx="1.500"/><rect x="13.500" y="13.500" width="6.500" height="6.500" rx="1.500"/>"#
            }
            Self::Native => {
                r#"<path d="m12 3 8 4.500v9L12 21l-8-4.500v-9z"/><path d="m4 7.500 8 4.500 8-4.500M12 12v9"/>"#
            }
            Self::Flatpak => {
                r#"<path d="m12 4 9 4.500-9 4.500-9-4.500z"/><path d="m3 12.500 9 4.500 9-4.500"/><path d="m3 16 9 4.500 9-4.500"/>"#
            }
            Self::AppImage => {
                r#"<path d="M14 3H6.500A1.500 1.500 0 0 0 5 4.500v15A1.500 1.500 0 0 0 6.500 21h11a1.500 1.500 0 0 0 1.500-1.500V8z"/><path d="M14 3v5h5"/><path d="M12 11v6M9.500 14.500 12 17l2.500-2.500"/>"#
            }
            Self::Search => r#"<circle cx="11" cy="11" r="7"/><path d="m20 20-4-4"/>"#,
            Self::Refresh => {
                r#"<path d="M20 12a8 8 0 1 1-2.400-5.700L20 8.500"/><path d="M20 4v4.500h-4.500"/>"#
            }
            Self::Open => {
                r#"<path d="M3 18.500V6a1.500 1.500 0 0 1 1.500-1.500H9L11.500 7H19a1.500 1.500 0 0 1 1.500 1.500V10"/><path d="M3 18.500 6 10h16l-3 8.500z"/>"#
            }
            Self::Restore => {
                r#"<path d="M4 12a8 8 0 1 0 2.400-5.700L4 8.500"/><path d="M4 4v4.500h4.500"/><path d="M12 8v4.500l3 1.800"/>"#
            }
            Self::Check => r#"<path d="M20 6 9 17l-5-5"/>"#,
            Self::Link => {
                r#"<path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5"/>"#
            }
            Self::Trash => {
                r#"<path d="M4.500 7h15M9.500 7V4.500h5V7M6.500 7l.8 12.500h9.400L17.500 7M10.300 10.500v5.500M13.700 10.500v5.500"/>"#
            }
            Self::Terminal => {
                r#"<rect x="3" y="4.500" width="18" height="15" rx="2"/><path d="m7 9.500 3 2.500-3 2.500M12.500 15H17"/>"#
            }
            Self::Settings => {
                r#"<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="17" r="2"/>"#
            }
            Self::Dot => r#"<circle cx="12" cy="12" r="4"/>"#,
            Self::Close => r#"<path d="M18 6 6 18M6 6l12 12"/>"#,
            Self::Alert => r#"<path d="M12 4 2.500 20h19z"/><path d="M12 10v4.500M12 17.300v.2"/>"#,
        }
    }

    fn handle(self) -> svg::Handle {
        svg::Handle::from_memory(
            format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{}</svg>"##,
                self.path()
            )
            .into_bytes(),
        )
    }
}

pub fn icon<'a>(icon: Icon, size: f32, color: impl Fn(&Theme) -> Color + 'a) -> Svg<'a> {
    svg(icon.handle())
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |theme, _| svg::Style {
            color: Some(color(theme)),
        })
}

/// The icon of an installed program.
#[derive(Debug, Clone)]
pub enum AppIcon {
    Vector(svg::Handle),
    Raster(image::Handle),
}

impl AppIcon {
    /// Decodes and shrinks the icon, so that scrolling through the list stays smooth.
    pub fn load(path: &Path) -> Option<Self> {
        const MAX_FILE: u64 = 8 * 1024 * 1024;
        /// Twice the drawn size, for high-resolution screens.
        const SIZE: u32 = 72;

        if std::fs::metadata(path).ok()?.len() > MAX_FILE {
            return None;
        }
        let bytes = std::fs::read(path).ok()?;
        // Not by extension: some tools store icons without one.
        if bytes.starts_with(b"\x89PNG") {
            let picture = ::image::load_from_memory(&bytes).ok()?;
            let small = picture.thumbnail(SIZE, SIZE).into_rgba8();
            let (w, h) = small.dimensions();
            return Some(Self::Raster(image::Handle::from_rgba(
                w,
                h,
                small.into_raw(),
            )));
        }
        let start = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
        start
            .contains("<svg")
            .then(|| Self::Vector(svg::Handle::from_memory(bytes)))
    }
}
