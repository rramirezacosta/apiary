#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod app;
mod design;
mod formats;
mod graphql;
mod grpc;
mod i18n;
mod openapi_lsp;
mod proto;
mod proto_lsp;
mod response;
mod spec;
mod theme;
mod ui;
mod window_controls;

use std::time::Duration;

use app::{CliAction, Workspace, install_application_commands, load_settings, parse_startup_args};
use gpui_kit::*;
use theme::{ThemePreset, apply_font_overrides, apply_theme_preset};

fn main() {
    let startup_targets = match parse_startup_args(std::env::args().skip(1)) {
        CliAction::Help => {
            println!(
                "Apiary {} — Native OpenAPI editor and API explorer",
                env!("CARGO_PKG_VERSION")
            );
            println!();
            println!("Usage: apiary [OPTIONS] [FILE | URL]...");
            println!();
            println!("Options:");
            println!("  -h, --help       Show this help message");
            println!("  -V, --version    Show version information");
            return;
        }
        CliAction::Version => {
            println!("Apiary {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        CliAction::Run(targets) => targets,
    };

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
            let preset =
                ThemePreset::from_id(&settings.theme_preset).unwrap_or(if settings.dark_theme {
                    ThemePreset::VscodeDark
                } else {
                    ThemePreset::VscodeLight
                });
            apply_theme_preset(cx, preset);
            apply_font_overrides(cx, &settings.ui_font_family, &settings.editor_font_family);
            install_application_commands(cx);

            #[cfg(target_os = "linux")]
            let window_options = WindowOptions {
                app_id: Some("apiary".to_string()),
                window_background: WindowBackgroundAppearance::Transparent,
                window_decorations: Some(WindowDecorations::Client),
                ..WindowOptions::default()
            };
            #[cfg(target_os = "windows")]
            let window_options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Apiary".into()),
                    appears_transparent: true,
                    ..TitlebarOptions::default()
                }),
                ..WindowOptions::default()
            };
            #[cfg(not(any(target_os = "linux", target_os = "windows")))]
            let window_options = WindowOptions::default();

            let targets = startup_targets.clone();
            gpui_kit::open_window(window_options, cx, move |window, cx| {
                cx.new(|cx| {
                    let mut workspace =
                        Workspace::new(window, cx, runtime_handle, client, settings);
                    workspace.open_startup_targets(targets, window, cx);
                    workspace
                })
            })
            .detach_and_log_err(cx);
        });
}
