mod app;
#[cfg(feature = "screenshot")]
mod dev;
mod icons;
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
            platform_specific: iced::window::settings::PlatformSpecific {
                application_id: APP_ID.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run()
}
