mod app;
#[cfg(feature = "screenshot")]
mod dev;
mod icons;
#[cfg(feature = "screenshot")]
mod mock;
mod style;
mod view;

/// Reverse-DNS id used for the .desktop file and as Wayland app id.
const APP_ID: &str = "com.burningstack.Reseed";

fn main() -> iced::Result {
    iced::application(app::App::new, app::App::update, app::App::view)
        .title("Reseed")
        .subscription(app::App::subscription)
        .theme(app::App::theme)
        .window(iced::window::Settings {
            size: iced::Size::new(1120.0, 760.0),
            // See `Message::Quit`.
            exit_on_close_request: false,
            min_size: Some(iced::Size::new(820.0, 480.0)),
            icon: window_icon(),
            platform_specific: iced::window::settings::PlatformSpecific {
                application_id: APP_ID.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run()
}

/// For X11. Wayland takes the icon from the .desktop file.
fn window_icon() -> Option<iced::window::Icon> {
    let png = include_bytes!("../../../assets/icons/png/128.png");
    let icon = image::load_from_memory(png).ok()?.into_rgba8();
    let (width, height) = icon.dimensions();
    iced::window::icon::from_rgba(icon.into_raw(), width, height).ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn window_icon_decodes() {
        assert!(super::window_icon().is_some());
    }
}
