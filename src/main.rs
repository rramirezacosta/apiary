mod response;
mod formats;
mod openapi_lsp;
mod ui;
mod window_controls;
mod i18n;
mod vim;
mod theme;
mod app;
mod api;
mod design;
mod spec;

use std::time::Duration;

use app::{Workspace, install_application_commands, load_settings};
use theme::{ThemePreset, apply_theme_preset};
use gpui_kit::*;

fn main() {
    let settings = load_settings();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to create Tokio runtime");
    let runtime_handle = runtime.handle().clone();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(settings.request_timeout_seconds))
        .build()
        .expect("failed to create Reqwest client");

    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let preset = ThemePreset::from_id(&settings.theme_preset).unwrap_or(
                if settings.dark_theme {
                    ThemePreset::VscodeDark
                } else {
                    ThemePreset::VscodeLight
                },
            );
            apply_theme_preset(cx, preset);
            install_application_commands(cx);

            #[cfg(target_os = "linux")]
            let window_options = WindowOptions {
                window_background: WindowBackgroundAppearance::Transparent,
                window_decorations: Some(WindowDecorations::Client),
                ..WindowOptions::default()
            };
            #[cfg(not(target_os = "linux"))]
            let window_options = WindowOptions::default();

            gpui_kit::open_window(window_options, cx, |window, cx| {
                cx.new(|cx| Workspace::new(window, cx, runtime_handle, client, settings))
            })
            .detach_and_log_err(cx);
        });
}