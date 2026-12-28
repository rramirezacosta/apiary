use super::documents::{SaveButtonState, save_button_state};
use super::settings::{
    accumulate_zoom_scroll_delta, bounded_setting_value, build_http_client,
    build_streaming_http_client, normalize_settings, step_editor_font_size,
};
use super::{
    AppSettings, EDITOR_FONT_SIZE_MIN, EDITOR_LINE_SPACING_MAX, PaneLayout, RequestHistoryEntry,
    SAMPLE_DOCUMENT, SettingsFeedback, append_bounded_chunk, atomic_write, auth_field_placeholders,
    auth_mode_label, auth_mode_value, format_reqwest_error, is_preview_visible,
    parameter_seed_value, relative_history_time, request_parameter_value, request_url_preview,
    sample_stats, should_send_escape_to_vim, toggle_preview_layout, utc_date_from_timestamp,
};
use crate::api::Operation;
use crate::formats::{
    convert_document, format_document_code_action, format_document_contents, language_for_path,
};
use crate::i18n::ui_text;
use crate::openapi_lsp::find_openapi_definition;
use crate::response::{parse_response, split_request_result};
use crate::spec::{self, Format};
use crate::theme::{ThemePreset, vscode_dark_theme_config, vscode_light_theme_config};
use crate::ui::{
    ExampleLanguage, RESPONSE_BODY_PREVIEW_CHAR_LIMIT, example_language, form_example_highlights,
    json_example_highlights, request_body_media_types, response_body_preview,
    selected_request_content_type, visible_schema_tree_lines, xml_example_highlights,
};
use crate::window_controls::{
    TabCloseButtonPosition, WindowControl, WindowControlsLayout, WindowControlsPosition,
    default_window_controls_layout, gnome_button_layout, kde_button_layout,
    resolve_tab_close_position, resolve_window_controls_layout,
};
use gpui_kit::component::theme::Theme;
use gpui_kit::{Hsla, ScrollDelta, TouchPhase, point, px};
use std::{
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[test]
fn save_button_stays_actionable_whenever_save_would_do_real_work() {
    // Unsaved edits always get the emphasized state.
    assert_eq!(
        save_button_state(true, true, true, false),
        SaveButtonState::Dirty
    );
    // Untitled documents, extension mismatches and external changes must not
    // disable Save even when the buffer is clean: saving routes to Save As or
    // is the deliberate resolution of the external change.
    assert_eq!(
        save_button_state(false, false, true, false),
        SaveButtonState::Actionable
    );
    assert_eq!(
        save_button_state(false, true, false, false),
        SaveButtonState::Actionable
    );
    assert_eq!(
        save_button_state(false, true, true, true),
        SaveButtonState::Actionable
    );
    // Clean, saved and nothing to resolve: the control is subdued.
    assert_eq!(
        save_button_state(false, true, true, false),
        SaveButtonState::Saved
    );
}

#[test]
fn preview_toggle_tracks_actual_visibility_across_layouts() {
    assert!(is_preview_visible(PaneLayout::Split, true, false, false));
    assert!(!is_preview_visible(PaneLayout::Split, true, false, true));
    assert!(!is_preview_visible(PaneLayout::Editor, true, false, false));
    assert!(is_preview_visible(PaneLayout::Preview, true, false, true));
    assert!(!is_preview_visible(PaneLayout::Preview, true, true, false));

    assert_eq!(
        toggle_preview_layout(PaneLayout::Preview, true, false, false),
        (PaneLayout::Editor, false)
    );
    assert_eq!(
        toggle_preview_layout(PaneLayout::Editor, true, false, false),
        (PaneLayout::Split, true)
    );
    assert_eq!(
        toggle_preview_layout(PaneLayout::Split, true, false, false),
        (PaneLayout::Editor, false)
    );
    assert_eq!(
        toggle_preview_layout(PaneLayout::Split, true, false, true),
        (PaneLayout::Preview, true)
    );
}

#[test]
fn escape_is_sent_to_vim_only_when_no_overlay_is_open() {
    assert!(should_send_escape_to_vim(true, false));
    assert!(!should_send_escape_to_vim(true, true));
    assert!(!should_send_escape_to_vim(false, false));
}

#[test]
fn app_settings_keep_defaults_for_older_files_and_round_trip_preferences() {
    let legacy: AppSettings = serde_json::from_str(r#"{"dark_theme":true}"#).unwrap();
    let legacy = normalize_settings(legacy);
    assert!(legacy.dark_theme);
    assert!(!legacy.vim_mode);
    assert!(legacy.show_line_numbers);
    assert_eq!(legacy.editor_font_size, 14);
    assert_eq!(legacy.editor_line_spacing_percent, 150);
    assert_eq!(legacy.ui_language, "en");
    assert_eq!(
        ui_text("es", "Show line numbers"),
        "Mostrar números de línea"
    );
    assert_eq!(
        ui_text("es", "Copy response body"),
        "Copiar cuerpo de la respuesta"
    );
    assert_eq!(ui_text("es", "Settings"), "Configuración");
    assert_eq!(ui_text("es", "Enabled"), "Activado");
    assert_eq!(ui_text("es", "Disabled"), "Desactivado");

    let settings = AppSettings {
        vim_mode: true,
        show_line_numbers: false,
        editor_font_size: 18,
        editor_line_spacing_percent: 125,
        ui_language: "es".to_string(),
        ..AppSettings::default()
    };
    let encoded = serde_json::to_vec(&settings).unwrap();
    let restored: AppSettings = serde_json::from_slice(&encoded).unwrap();
    assert!(restored.vim_mode);
    assert!(!restored.show_line_numbers);
    assert_eq!(restored.editor_font_size, 18);
    assert_eq!(restored.editor_line_spacing_percent, 125);
    assert_eq!(restored.ui_language, "es");
}

#[test]
fn editor_typography_settings_are_bounded_and_reject_non_numbers() {
    assert_eq!(bounded_setting_value("", 14, 10, 24), Some(14));
    assert_eq!(bounded_setting_value("9", 14, 10, 24), Some(10));
    assert_eq!(bounded_setting_value("300", 14, 10, 24), Some(24));
    assert_eq!(bounded_setting_value("large", 14, 10, 24), None);

    let settings = normalize_settings(AppSettings {
        editor_font_size: 1,
        editor_line_spacing_percent: 250,
        ..AppSettings::default()
    });
    assert_eq!(settings.editor_font_size, EDITOR_FONT_SIZE_MIN);
    assert_eq!(
        settings.editor_line_spacing_percent,
        EDITOR_LINE_SPACING_MAX
    );
}

#[test]
fn editor_font_size_steps_through_fixed_presets() {
    // Stepping up across presets 12 -> 14 -> 16 -> 18, clamping at 18.
    assert_eq!(step_editor_font_size(12, true), 14);
    assert_eq!(step_editor_font_size(14, true), 16);
    assert_eq!(step_editor_font_size(16, true), 18);
    assert_eq!(step_editor_font_size(18, true), 18);

    // Stepping down across presets 18 -> 16 -> 14 -> 12, clamping at 12.
    assert_eq!(step_editor_font_size(18, false), 16);
    assert_eq!(step_editor_font_size(16, false), 14);
    assert_eq!(step_editor_font_size(14, false), 12);
    assert_eq!(step_editor_font_size(12, false), 12);

    // Non-preset sizes move to the nearest preset in the requested direction
    // and never jump backwards when already past a bound.
    assert_eq!(step_editor_font_size(10, true), 12);
    assert_eq!(step_editor_font_size(10, false), 10);
    assert_eq!(step_editor_font_size(13, true), 14);
    assert_eq!(step_editor_font_size(13, false), 12);
    assert_eq!(step_editor_font_size(20, true), 20);
    assert_eq!(step_editor_font_size(20, false), 18);
}

#[test]
fn ctrl_wheel_scroll_delta_accumulates_pixels_and_steps_lines() {
    let mut accum = 0.0;

    // Discrete line ticks step immediately.
    assert_eq!(
        accumulate_zoom_scroll_delta(
            &mut accum,
            ScrollDelta::Lines(point(0.0, 1.0)),
            TouchPhase::Moved
        ),
        1
    );
    assert_eq!(
        accumulate_zoom_scroll_delta(
            &mut accum,
            ScrollDelta::Lines(point(0.0, -1.0)),
            TouchPhase::Moved
        ),
        -1
    );
    assert_eq!(
        accumulate_zoom_scroll_delta(
            &mut accum,
            ScrollDelta::Lines(point(1.0, 0.0)),
            TouchPhase::Moved
        ),
        0
    );

    // High-resolution pixel deltas accumulate until threshold.
    assert_eq!(
        accumulate_zoom_scroll_delta(
            &mut accum,
            ScrollDelta::Pixels(point(px(0.0), px(12.0))),
            TouchPhase::Moved
        ),
        0
    );
    assert_eq!(
        accumulate_zoom_scroll_delta(
            &mut accum,
            ScrollDelta::Pixels(point(px(0.0), px(12.0))),
            TouchPhase::Moved
        ),
        1
    );

    // Direction reversal resets prior partial accumulation.
    assert_eq!(
        accumulate_zoom_scroll_delta(
            &mut accum,
            ScrollDelta::Pixels(point(px(0.0), px(15.0))),
            TouchPhase::Moved
        ),
        0
    );
    assert_eq!(
        accumulate_zoom_scroll_delta(
            &mut accum,
            ScrollDelta::Pixels(point(px(0.0), px(-15.0))),
            TouchPhase::Moved
        ),
        0
    );
    assert_eq!(
        accumulate_zoom_scroll_delta(
            &mut accum,
            ScrollDelta::Pixels(point(px(0.0), px(-10.0))),
            TouchPhase::Moved
        ),
        -1
    );

    // Gesture end resets partial accumulation.
    assert_eq!(
        accumulate_zoom_scroll_delta(
            &mut accum,
            ScrollDelta::Pixels(point(px(0.0), px(20.0))),
            TouchPhase::Moved
        ),
        0
    );
    assert_eq!(
        accumulate_zoom_scroll_delta(
            &mut accum,
            ScrollDelta::Pixels(point(px(0.0), px(0.0))),
            TouchPhase::Ended
        ),
        0
    );
    assert_eq!(
        accumulate_zoom_scroll_delta(
            &mut accum,
            ScrollDelta::Pixels(point(px(0.0), px(10.0))),
            TouchPhase::Moved
        ),
        0
    );
}

#[test]
fn response_body_preview_collapses_by_unicode_characters_and_expands() {
    let body = "é".repeat(RESPONSE_BODY_PREVIEW_CHAR_LIMIT + 2);

    let preview = response_body_preview(&body, false);

    assert!(preview.starts_with(&"é".repeat(RESPONSE_BODY_PREVIEW_CHAR_LIMIT)));
    assert!(preview.ends_with("… response body collapsed …"));
    assert_eq!(response_body_preview(&body, true), body);
    assert_eq!(response_body_preview("short", false), "short");
}

#[test]
fn request_url_preview_substitutes_path_and_enabled_query_params() {
    let url = request_url_preview(
        "https://example.test/v1/",
        "/pets/{id}",
        &[
            (
                "path".to_string(),
                "id".to_string(),
                "a/b".to_string(),
                true,
            ),
            (
                "query".to_string(),
                "q".to_string(),
                "bruno api".to_string(),
                true,
            ),
            (
                "query".to_string(),
                "off".to_string(),
                "1".to_string(),
                false,
            ),
        ],
    );
    assert_eq!(url, "https://example.test/v1/pets/a%2Fb?q=bruno+api");
    let graphql = request_url_preview("https://example.test/graphql/", "", &[]);
    assert_eq!(graphql, "https://example.test/graphql");
}

#[test]
fn request_parameter_values_follow_schema_types() {
    assert_eq!(
        request_parameter_value(&serde_json::json!({"type": "integer"}), "42"),
        serde_json::json!(42)
    );
    assert_eq!(
        request_parameter_value(&serde_json::json!({"type": "boolean"}), "true"),
        serde_json::json!(true)
    );
    assert_eq!(
        request_parameter_value(&serde_json::json!({"type": "string"}), " 42 "),
        serde_json::json!(" 42 ")
    );
    let parameter = crate::api::Parameter {
        name: "limit".to_string(),
        location: "query".to_string(),
        required: false,
        style: "form".to_string(),
        explode: true,
        schema: serde_json::json!({"type": "integer", "default": 20}),
        description: String::new(),
        example: None,
    };
    assert_eq!(parameter_seed_value(&parameter), "20");
}

#[test]
fn split_request_result_separates_summary_headers_and_body() {
    let (summary, headers, body) =
        split_request_result("HTTP 200 OK · 12 ms · 5 bytes\nx-a: 1\n\nhello");
    assert_eq!(summary.as_deref(), Some("HTTP 200 OK · 12 ms · 5 bytes"));
    assert_eq!(headers, "x-a: 1");
    assert_eq!(body, "hello");
    let (summary, headers, body) = split_request_result("Request failed: boom");
    assert!(summary.is_none());
    assert!(headers.is_empty());
    assert_eq!(body, "Request failed: boom");
    let (summary, headers, body) =
        split_request_result("GRPC 0 OK · 405 ms\ncontent-type: application/grpc\n\n{\"v\":\"6\"}");
    assert_eq!(summary.as_deref(), Some("GRPC 0 OK · 405 ms"));
    assert_eq!(headers, "content-type: application/grpc");
    assert_eq!(body, "{\"v\":\"6\"}");
    let (summary, headers, body) =
        split_request_result("GRPC stream · 2 message(s) received\n\n{\"v\":\"6\"}");
    assert_eq!(
        summary.as_deref(),
        Some("GRPC stream · 2 message(s) received")
    );
    assert!(headers.is_empty());
    assert_eq!(body, "{\"v\":\"6\"}");
    let (summary, _, body) = split_request_result("GRPC 0 OK · 5 ms");
    assert_eq!(summary.as_deref(), Some("GRPC 0 OK · 5 ms"));
    assert!(body.is_empty());
}

#[test]
fn sample_stats_count_sample_operations_and_schemas() {
    assert_eq!(sample_stats(), (1, 1));
}

#[test]
fn parse_response_extracts_status_metrics_headers_and_body() {
    let parsed = parse_response("HTTP 404 Not Found · 3 ms · 9 bytes\nx-a: 1\n\nmissing");
    assert_eq!(
        parsed.summary.as_deref(),
        Some("HTTP 404 Not Found · 3 ms · 9 bytes")
    );
    assert_eq!(parsed.status, "HTTP 404 Not Found");
    assert_eq!(parsed.status_code(), Some("404"));
    assert_eq!(parsed.metrics, ["3 ms", "9 bytes"]);
    assert_eq!(parsed.headers, "x-a: 1");
    assert_eq!(parsed.body, "missing");

    let failed = parse_response("Request failed: boom");
    assert!(failed.summary.is_none());
    assert_eq!(failed.status_code(), None);
    assert!(failed.metrics.is_empty());
    assert_eq!(failed.body, "Request failed: boom");

    let grpc_ok =
        parse_response("GRPC 0 OK · 405 ms\ncontent-type: application/grpc\n\n{\"v\":\"6\"}");
    assert_eq!(grpc_ok.status, "GRPC 0 OK");
    assert_eq!(grpc_ok.status_code(), Some("0"));
    assert_eq!(grpc_ok.metrics, ["405 ms"]);
    assert_eq!(grpc_ok.headers, "content-type: application/grpc");
    assert_eq!(grpc_ok.body, "{\"v\":\"6\"}");

    let empty = parse_response("");
    assert!(empty.summary.is_none());
    assert!(empty.body.is_empty());
}

#[test]
fn unsupported_interface_language_falls_back_to_english() {
    let settings = normalize_settings(AppSettings {
        ui_language: "xx-unknown".to_string(),
        ..AppSettings::default()
    });
    assert_eq!(settings.ui_language, "en");
    // Registered languages are kept.
    let settings = normalize_settings(AppSettings {
        ui_language: "fr".to_string(),
        ..AppSettings::default()
    });
    assert_eq!(settings.ui_language, "fr");
}

#[test]
fn editor_theme_setting_follows_or_overrides_the_interface_theme() {
    // Unknown ids fall back to "follow the interface theme".
    let settings = normalize_settings(AppSettings {
        editor_theme_preset: "not-a-theme".to_string(),
        ..AppSettings::default()
    });
    assert_eq!(settings.editor_theme_preset, "");
    // Known ids are kept.
    let settings = normalize_settings(AppSettings {
        editor_theme_preset: "dracula".to_string(),
        ..AppSettings::default()
    });
    assert_eq!(settings.editor_theme_preset, "dracula");
    // Presets that define editor colors resolve a highlight theme.
    assert!(ThemePreset::VscodeDark.highlight_theme().is_some());
    assert!(ThemePreset::Dracula.highlight_theme().is_some());
}

#[test]
fn vscode_dark_theme_configuration_is_valid() {
    let theme = vscode_dark_theme_config();

    assert_eq!(theme.name.as_ref(), "VS Code Dark+");
    assert_eq!(theme.mode, super::ThemeMode::Dark);
    assert!(theme.highlight.is_some());
    assert_eq!(theme.radius, Some(6));
    assert_eq!(theme.radius_lg, Some(8));
    assert_eq!(theme.window_radius, Some(16));
    assert_eq!(theme.colors.ring.as_deref(), Some("#569cd6"));
    assert_eq!(theme.colors.link.as_deref(), Some("#79a9ff"));
    assert_eq!(theme.colors.primary.as_deref(), Some("#2f6fd0"));
}

#[test]
fn all_theme_presets_have_valid_configurations() {
    let mut ids = std::collections::HashSet::new();
    for preset in ThemePreset::all() {
        assert!(
            ids.insert(preset.id()),
            "duplicate theme id {}",
            preset.id()
        );
        assert_eq!(ThemePreset::from_id(preset.id()), Some(preset));
        let config = preset.config();
        assert!(!config.name.is_empty(), "{}", preset.id());
        assert_eq!(
            config.mode == super::ThemeMode::Dark,
            preset.is_dark(),
            "{}",
            preset.id()
        );
        assert!(config.highlight.is_some(), "{}", preset.id());
        assert_eq!(config.radius, Some(6), "{}", preset.id());
        assert_eq!(config.radius_lg, Some(8), "{}", preset.id());
        assert_eq!(config.window_radius, Some(16), "{}", preset.id());
    }
}

#[test]
fn high_contrast_theme_keeps_text_at_wcag_aaa_contrast() {
    let theme: serde_json::Value =
        serde_json::from_str(include_str!("../../themes/high-contrast.json")).unwrap();
    let colors = &theme["colors"];

    fn luminance(color: &str) -> f64 {
        let hex = color.strip_prefix('#').unwrap();
        let channel = |index| {
            let value = u8::from_str_radix(&hex[index..index + 2], 16).unwrap() as f64 / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(0) + 0.7152 * channel(2) + 0.0722 * channel(4)
    }

    fn contrast_ratio(foreground: &str, background: &str) -> f64 {
        let (lighter, darker) = {
            let foreground = luminance(foreground);
            let background = luminance(background);
            if foreground > background {
                (foreground, background)
            } else {
                (background, foreground)
            }
        };
        (lighter + 0.05) / (darker + 0.05)
    }

    let background = colors["background"].as_str().unwrap();
    for color in [
        colors["foreground"].as_str().unwrap(),
        colors["muted.foreground"].as_str().unwrap(),
        colors["link"].as_str().unwrap(),
        colors["list.highlight.foreground"].as_str().unwrap(),
    ] {
        assert!(
            contrast_ratio(color, background) >= 7.0,
            "{color} does not meet 7:1 contrast against {background}"
        );
    }

    for (token, style) in theme["highlight"]["syntax"].as_object().unwrap() {
        let color = style["color"].as_str().unwrap();
        assert!(
            contrast_ratio(color, background) >= 7.0,
            "syntax token {token} color {color} does not meet 7:1 contrast against {background}"
        );
    }
}

#[test]
fn all_themes_maintain_wcag_aa_contrast_on_request_page() {
    fn parse_rgb(hex: &str) -> (f64, f64, f64) {
        let hex = hex.strip_prefix('#').unwrap();
        (
            u8::from_str_radix(&hex[0..2], 16).unwrap() as f64,
            u8::from_str_radix(&hex[2..4], 16).unwrap() as f64,
            u8::from_str_radix(&hex[4..6], 16).unwrap() as f64,
        )
    }
    fn luminance(rgb: (f64, f64, f64)) -> f64 {
        let lin = |c: f64| {
            let v = c / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(rgb.0) + 0.7152 * lin(rgb.1) + 0.0722 * lin(rgb.2)
    }
    fn contrast_ratio(fg: (f64, f64, f64), bg: (f64, f64, f64)) -> f64 {
        let (l1, l2) = (luminance(fg), luminance(bg));
        let (lighter, darker) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
        (lighter + 0.05) / (darker + 0.05)
    }
    fn blend(fg: (f64, f64, f64), bg: (f64, f64, f64), alpha: f64) -> (f64, f64, f64) {
        (
            fg.0 * alpha + bg.0 * (1.0 - alpha),
            fg.1 * alpha + bg.1 * (1.0 - alpha),
            fg.2 * alpha + bg.2 * (1.0 - alpha),
        )
    }

    for preset in ThemePreset::all() {
        let config = preset.config();
        let json = serde_json::to_value(config.as_ref()).unwrap();
        let colors = &json["colors"];
        let id = preset.id();

        let bg = parse_rgb(colors["background"].as_str().unwrap());
        let fg = parse_rgb(colors["foreground"].as_str().unwrap());
        let muted_bg = parse_rgb(colors["muted.background"].as_str().unwrap());
        let muted_fg = parse_rgb(colors["muted.foreground"].as_str().unwrap());
        let blue = parse_rgb(colors["base.blue"].as_str().unwrap());

        // Active tab text on active tab surface (`background`)
        assert!(
            contrast_ratio(fg, bg) >= 4.5,
            "{id}: active tab fg/bg contrast {:.2} < 4.5",
            contrast_ratio(fg, bg)
        );
        // Inactive tab text (`muted_foreground`) on tab bar (`muted`)
        assert!(
            contrast_ratio(muted_fg, muted_bg) >= 4.5,
            "{id}: inactive tab muted_fg/muted_bg contrast {:.2} < 4.5",
            contrast_ratio(muted_fg, muted_bg)
        );
        // Table headers & descriptions (`muted_foreground`) on pane (`background`)
        assert!(
            contrast_ratio(muted_fg, bg) >= 4.5,
            "{id}: muted_fg/bg contrast {:.2} < 4.5",
            contrast_ratio(muted_fg, bg)
        );
        // Active tab accent underline (`blue`) against both tab bar & pane surface
        assert!(
            contrast_ratio(blue, muted_bg) >= 4.5,
            "{id}: active tab underline blue/muted_bg contrast {:.2} < 4.5",
            contrast_ratio(blue, muted_bg)
        );
        assert!(
            contrast_ratio(blue, bg) >= 4.5,
            "{id}: active tab underline blue/bg contrast {:.2} < 4.5",
            contrast_ratio(blue, bg)
        );
        // Selected chip (`foreground` on 12% blue tint over both `background` and `muted`)
        let chip_over_bg = blend(blue, bg, 0.12);
        let chip_over_muted = blend(blue, muted_bg, 0.12);
        assert!(
            contrast_ratio(fg, chip_over_bg) >= 4.5,
            "{id}: selected chip over bg contrast {:.2} < 4.5",
            contrast_ratio(fg, chip_over_bg)
        );
        assert!(
            contrast_ratio(fg, chip_over_muted) >= 4.5,
            "{id}: selected chip over muted contrast {:.2} < 4.5",
            contrast_ratio(fg, chip_over_muted)
        );
    }
}

#[test]
fn normalize_settings_derives_theme_preset_from_dark_flag() {
    let dark = normalize_settings(AppSettings {
        dark_theme: true,
        ..AppSettings::default()
    });
    assert_eq!(dark.theme_preset, "vscode-dark");
    assert!(dark.dark_theme);

    let light = normalize_settings(AppSettings::default());
    assert_eq!(light.theme_preset, "vscode-light");
    assert!(!light.dark_theme);

    let dracula = normalize_settings(AppSettings {
        dark_theme: false,
        theme_preset: "dracula".to_string(),
        ..AppSettings::default()
    });
    assert_eq!(dracula.theme_preset, "dracula");
    assert!(dracula.dark_theme);

    let unknown = normalize_settings(AppSettings {
        dark_theme: true,
        theme_preset: "not-a-theme".to_string(),
        ..AppSettings::default()
    });
    assert_eq!(unknown.theme_preset, "vscode-dark");
}

#[test]
fn vscode_light_theme_configuration_is_valid() {
    let theme = vscode_light_theme_config();

    assert_eq!(theme.name.as_ref(), "VS Code Light+");
    assert_eq!(theme.mode, super::ThemeMode::Light);
    assert!(theme.highlight.is_some());
    assert_eq!(theme.radius, Some(6));
    assert_eq!(theme.radius_lg, Some(8));
    assert_eq!(theme.window_radius, Some(16));
    assert_eq!(theme.colors.primary.as_deref(), Some("#0e639c"));
    assert_eq!(theme.colors.background.as_deref(), Some("#ffffff"));
}

#[test]
fn follows_gnome_window_button_layout() {
    assert_eq!(
        gnome_button_layout("'close,minimize,maximize:appmenu'"),
        Some(WindowControlsLayout {
            position: WindowControlsPosition::Left,
            order: vec![
                WindowControl::Close,
                WindowControl::Minimize,
                WindowControl::Maximize,
            ],
        }),
    );
    assert_eq!(
        gnome_button_layout("'appmenu:maximize,close,minimize'"),
        Some(WindowControlsLayout {
            position: WindowControlsPosition::Right,
            order: vec![
                WindowControl::Maximize,
                WindowControl::Close,
                WindowControl::Minimize,
            ],
        }),
    );
    assert_eq!(gnome_button_layout("'appmenu:'"), None);
}

#[test]
fn follows_kde_window_button_layout() {
    let left_kwinrc = "\
[Windows]
FocusPolicy=ClickToFocus

[org.kde.kdecoration2]
ButtonsOnLeft=XIA
ButtonsOnRight=M
";
    assert_eq!(
        kde_button_layout(left_kwinrc),
        Some(WindowControlsLayout {
            position: WindowControlsPosition::Left,
            order: vec![
                WindowControl::Close,
                WindowControl::Minimize,
                WindowControl::Maximize,
            ],
        }),
    );

    let right_kwinrc = "\
[org.kde.kdecoration2]
ButtonsOnLeft=M
ButtonsOnRight=IAX
";
    assert_eq!(
        kde_button_layout(right_kwinrc),
        Some(WindowControlsLayout {
            position: WindowControlsPosition::Right,
            order: vec![
                WindowControl::Minimize,
                WindowControl::Maximize,
                WindowControl::Close,
            ],
        }),
    );

    assert_eq!(
        kde_button_layout("[Windows]\nBorderlessMaximizedWindows=true\n"),
        None
    );
}

#[test]
fn resolves_tab_close_button_position_from_setting_and_platform() {
    let left_system = default_window_controls_layout(WindowControlsPosition::Left);
    let right_system = default_window_controls_layout(WindowControlsPosition::Right);

    assert_eq!(
        resolve_tab_close_position(TabCloseButtonPosition::Auto, &left_system),
        WindowControlsPosition::Left,
    );
    assert_eq!(
        resolve_tab_close_position(TabCloseButtonPosition::Auto, &right_system),
        WindowControlsPosition::Right,
    );
    assert_eq!(
        resolve_tab_close_position(TabCloseButtonPosition::Left, &right_system),
        WindowControlsPosition::Left,
    );
    assert_eq!(
        resolve_tab_close_position(TabCloseButtonPosition::Right, &left_system),
        WindowControlsPosition::Right,
    );

    // Older settings files without the field default to Auto, and explicit
    // values round-trip cleanly.
    let legacy: AppSettings = serde_json::from_str("{}").unwrap();
    assert_eq!(
        legacy.window_controls_position,
        TabCloseButtonPosition::Auto
    );
    assert_eq!(
        legacy.tab_close_button_position,
        TabCloseButtonPosition::Auto
    );

    let custom = AppSettings {
        window_controls_position: TabCloseButtonPosition::Left,
        tab_close_button_position: TabCloseButtonPosition::Right,
        ..Default::default()
    };
    let json = serde_json::to_string(&custom).unwrap();
    let parsed: AppSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(
        parsed.window_controls_position,
        TabCloseButtonPosition::Left
    );
    assert_eq!(
        parsed.tab_close_button_position,
        TabCloseButtonPosition::Right
    );

    // Overriding window controls switches side and default button order, while
    // keeping a custom system order when the requested side already matches.
    let custom_right = WindowControlsLayout {
        position: WindowControlsPosition::Right,
        order: vec![WindowControl::Close, WindowControl::Maximize],
    };
    assert_eq!(
        resolve_window_controls_layout(TabCloseButtonPosition::Auto, &custom_right),
        custom_right,
    );
    assert_eq!(
        resolve_window_controls_layout(TabCloseButtonPosition::Right, &custom_right),
        custom_right,
    );
    assert_eq!(
        resolve_window_controls_layout(TabCloseButtonPosition::Left, &custom_right),
        left_system,
    );
    assert_eq!(
        resolve_window_controls_layout(TabCloseButtonPosition::Right, &left_system),
        right_system,
    );
}

#[test]
fn detects_language_from_extension_and_content() {
    assert_eq!(language_for_path(Path::new("api.json"), "{}"), "json");
    assert_eq!(language_for_path(Path::new("api.JSON"), "{}"), "json");
    assert_eq!(language_for_path(Path::new("api.yml"), "{}"), "yaml");
    assert_eq!(
        language_for_path(Path::new("api"), " {\"openapi\": \"3.1.0\"}"),
        "json"
    );
    assert_eq!(
        language_for_path(Path::new("api"), "openapi: 3.1.0"),
        "yaml"
    );
    assert_eq!(
        language_for_path(Path::new("schema.graphql"), ""),
        "graphql"
    );
    assert_eq!(language_for_path(Path::new("schema.GQL"), ""), "graphql");
}

#[test]
fn converts_valid_yaml_and_json_and_rejects_invalid_input() {
    let yaml = "openapi: 3.1.0\npaths: {}\n";
    let json = convert_document(yaml, "json").unwrap();
    assert!(json.contains("\"openapi\": \"3.1.0\""));
    let formatted_yaml = convert_document(&json, "yaml").unwrap();
    assert!(formatted_yaml.contains("openapi: 3.1.0"));
    assert!(convert_document("openapi: [", "json").is_none());
}

#[test]
fn format_code_action_is_offered_only_when_it_can_format_an_api_document() {
    let source = r#"{"openapi":"3.1.0","info":{"title":"API","version":"1.0.0"},"paths":{}}"#;
    let action = format_document_code_action(source, "json", "Format API document").unwrap();
    assert_eq!(action.title, "Format API document");
    assert_eq!(action.kind, Some(lsp_types::CodeActionKind::SOURCE));
    let formatted = format_document_contents(source, "json").unwrap();
    assert!(formatted.contains("\n  \"openapi\": \"3.1.0\""));
    assert!(format_document_code_action(&formatted, "json", "Format API document").is_none());
    let yaml = "openapi: 3.1.0\ninfo: { title: API, version: 1.0.0 }\npaths: {}\n";
    assert!(format_document_code_action(yaml, "yaml", "Format API document").is_some());
    assert!(format_document_code_action("openapi: [", "yaml", "Format API document").is_none());
    assert!(format_document_code_action("just text", "yaml", "Format API document").is_none());
}

#[test]
fn persisted_query_hashes_round_trip_through_settings() {
    let mut settings = super::AppSettings::default();
    settings
        .persisted_query_hashes
        .insert("api.graphql::/query/user".to_string(), "abc".to_string());
    let encoded = serde_json::to_vec(&settings).unwrap();
    let decoded: super::AppSettings = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(
        decoded.persisted_query_hashes["api.graphql::/query/user"],
        "abc"
    );
}

#[test]
fn document_drafts_round_trip_without_losing_recovery_content() {
    let draft = super::DocumentDraft {
        path: Some(Path::new("api.yaml").to_path_buf()),
        title: "api.yaml".to_string(),
        language: "yaml".to_string(),
        contents: "openapi: 3.1.0\n".to_string(),
        dirty: true,
        attached_schema: Some("type Query { hello: String }".to_string()),
        attached_schema_source: Some("https://api.test/graphql".to_string()),
    };
    let encoded = serde_json::to_vec(&draft).unwrap();
    let decoded: super::DocumentDraft = serde_json::from_slice(&encoded).unwrap();

    assert_eq!(decoded.path, draft.path);
    assert_eq!(decoded.title, draft.title);
    assert_eq!(decoded.language, draft.language);
    assert_eq!(decoded.contents, draft.contents);
    assert_eq!(decoded.dirty, draft.dirty);
    assert_eq!(decoded.attached_schema, draft.attached_schema);
    assert_eq!(decoded.attached_schema_source, draft.attached_schema_source);
}

#[test]
fn response_chunks_are_capped_at_the_configured_byte_limit() {
    let mut body = Vec::new();
    assert!(!append_bounded_chunk(&mut body, b"123", 5));
    assert!(append_bounded_chunk(&mut body, b"456", 5));
    assert_eq!(body, b"12345");
}

#[test]
fn old_request_history_without_operation_path_remains_loadable() {
    let entry: RequestHistoryEntry = serde_json::from_str(
        r#"{"method":"GET","url":"https://example.test/pets","status":"200","timestamp":1}"#,
    )
    .unwrap();

    assert_eq!(entry.operation_path, "");
}

#[test]
fn embedded_sample_is_a_valid_openapi_document() {
    let analysis = spec::analyze(SAMPLE_DOCUMENT, Format::Yaml, None, false);

    assert!(
        analysis.document.is_some(),
        "sample failed to parse: {:?}",
        analysis.diagnostics
    );
    assert!(
        analysis.diagnostics.is_empty(),
        "sample has diagnostics: {:?}",
        analysis.diagnostics
    );
}

#[test]
fn collapsed_schema_branch_hides_only_its_descendants() {
    let lines = vec![
        "Pet: object".to_string(),
        "  address: object".to_string(),
        "    city: string".to_string(),
        "  name: string".to_string(),
    ];
    let collapsed = std::collections::HashSet::from(["Pet:1".to_string()]);

    let visible = visible_schema_tree_lines("Pet", &lines, &collapsed);

    assert_eq!(
        visible
            .iter()
            .map(|(_, line, _, _)| line.as_str())
            .collect::<Vec<_>>(),
        vec!["Pet: object", "  address: object", "  name: string"]
    );
    assert!(
        visible[1].3,
        "the collapsed property should remain expandable"
    );
}

#[test]
fn atomic_write_replaces_existing_file_contents() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!("apiary-atomic-write-{unique}"));
    fs::create_dir(&directory).unwrap();
    let path = directory.join("settings.json");
    fs::write(&path, b"old").unwrap();

    atomic_write(&path, b"new").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"new");

    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn request_content_type_defaults_to_json_and_accepts_declared_types() {
    let operation = Operation {
        method: "POST".to_string(),
        path: "/pets".to_string(),
        tag: "Pets".to_string(),
        summary: String::new(),
        description: String::new(),
        operation_id: String::new(),
        deprecated: false,
        secured: false,
        is_webhook: false,
        callbacks: Vec::new(),
        servers: Vec::new(),
        server_infos: Vec::new(),
        parameters: Vec::new(),
        request_body: Some(serde_json::json!({
            "content": {
                "application/json": {},
                "application/xml": {}
            }
        })),
        responses: Vec::new(),
        external_docs: None,
        grpc: None,
    };

    let media_types = request_body_media_types(&operation);
    assert_eq!(media_types.len(), 2);
    assert!(media_types.contains(&"application/json".to_string()));
    assert!(media_types.contains(&"application/xml".to_string()));
    assert_eq!(
        selected_request_content_type(&operation, ""),
        "application/json"
    );
    assert_eq!(
        selected_request_content_type(&operation, "application/xml"),
        "application/xml"
    );
}

#[test]
fn finds_openapi_schema_definitions_from_references() {
    use gpui_kit::base::input::Rope;

    let yaml = "openapi: 3.1.0\npaths:\n  /pets:\n    get:\n      responses:\n        '200':\n          content:\n            application/json:\n              schema:\n                $ref: '#/components/schemas/Pet'\ncomponents:\n  schemas:\n    Pet:\n      type: object\n";
    let offset = yaml.find("#/components/schemas/Pet").unwrap() + 4;
    let link = find_openapi_definition(&Rope::from(yaml), offset).unwrap();
    assert_eq!(link.target_selection_range.start.line, 12);
    assert_eq!(link.target_selection_range.start.character, 4);

    let json = "{\n  \"paths\": {\n    \"/pets\": {\n      \"get\": {\n        \"schema\": {\n          \"$ref\": \"#/components/schemas/Pet\"\n        }\n      }\n    }\n  },\n  \"components\": {\n    \"schemas\": {\n      \"Pet\": {\n        \"type\": \"object\"\n      }\n    }\n  }\n}";
    let offset = json.find("#/components/schemas/Pet").unwrap() + 4;
    let link = find_openapi_definition(&Rope::from(json), offset).unwrap();
    assert_eq!(link.target_selection_range.start.line, 12);
    assert_eq!(link.target_selection_range.start.character, 7);

    let offset = json.find("object").unwrap();
    assert!(find_openapi_definition(&Rope::from(json), offset).is_none());

    let offset = SAMPLE_DOCUMENT.find("#/components/schemas/Pet").unwrap() + 4;
    let link = find_openapi_definition(&Rope::from(SAMPLE_DOCUMENT), offset).unwrap();
    assert_eq!(link.target_selection_range.start.line, 30);
    assert_eq!(link.target_selection_range.start.character, 4);
}

#[test]
fn highlights_example_payloads_by_media_type() {
    let theme = Theme::default();
    let has = |spans: &[(std::ops::Range<usize>, gpui_kit::HighlightStyle)],
               code: &str,
               text: &str,
               color: Hsla| {
        spans
            .iter()
            .any(|(range, style)| &code[range.clone()] == text && style.color == Some(color))
    };

    let json =
        "{\n  \"id\": 10,\n  \"name\": \"doggie\",\n  \"active\": true,\n  \"note\": null\n}";
    assert_eq!(
        example_language("application/json", json),
        ExampleLanguage::Json
    );
    let spans = json_example_highlights(json, &theme);
    assert!(has(&spans, json, "\"id\"", theme.blue));
    assert!(has(&spans, json, "\"doggie\"", theme.green));
    assert!(has(&spans, json, "10", theme.yellow));
    assert!(has(&spans, json, "true", theme.magenta));
    assert!(has(&spans, json, "null", theme.red));
    assert!(
        spans.iter().all(
            |(range, _)| json.is_char_boundary(range.start) && json.is_char_boundary(range.end)
        )
    );

    let xml = "<pet id=\"10\">doggie</pet>";
    assert_eq!(
        example_language("application/xml", xml),
        ExampleLanguage::Xml
    );
    let spans = xml_example_highlights(xml, &theme);
    assert!(has(&spans, xml, "pet", theme.blue));
    assert!(has(&spans, xml, "id", theme.cyan));
    assert!(has(&spans, xml, "\"10\"", theme.green));

    let form = "name=doggie&status=available";
    assert_eq!(
        example_language("application/x-www-form-urlencoded", form),
        ExampleLanguage::Form
    );
    let spans = form_example_highlights(form, &theme);
    assert!(has(&spans, form, "name", theme.blue));
    assert!(has(&spans, form, "doggie", theme.green));
    assert!(has(&spans, form, "status", theme.blue));
    assert!(has(&spans, form, "available", theme.green));
}

#[test]
fn auth_modes_normalize_and_provide_field_placeholders() {
    assert_eq!(auth_mode_value(" BEARER "), "bearer");
    assert_eq!(auth_mode_value("unknown"), "none");
    assert_eq!(auth_mode_label("bearer"), "Bearer token");
    assert_eq!(
        auth_field_placeholders("query"),
        ("API-key value (memory only)", "Query parameter name")
    );
    assert_eq!(
        auth_field_placeholders("none").0,
        "Credential value (memory only)"
    );
}

#[test]
fn history_relative_times_use_reader_friendly_units() {
    let now = 1_700_000_000;
    assert_eq!(relative_history_time(now, now, "en"), "just now");
    assert_eq!(relative_history_time(now - 5_400, now, "en"), "1 h ago");
    assert_eq!(relative_history_time(now - 5_400, now, "es"), "hace 1 h");
    assert_eq!(relative_history_time(now - 172_800, now, "en"), "2 d ago");
    assert_eq!(utc_date_from_timestamp(0), "1970-01-01");
    assert_eq!(utc_date_from_timestamp(now), "2023-11-14");
}

#[test]
fn settings_feedback_distinguishes_success_from_errors() {
    assert!(!SettingsFeedback::success("Saved").is_error);
    assert!(SettingsFeedback::error("Invalid").is_error);
}

/// Arrow keys must be owned by the Vim engine, not the host editor's Move*
/// actions. This dispatches real keystrokes through the window so the keymap
/// and capture_action path are exercised; feeding `on_editor_key_down`
/// directly (as the other Vim tests do) cannot catch a routing regression.
#[test]
fn vim_arrow_keys_drive_the_engine_instead_of_the_host_caret() {
    use super::vim_engine::position_to_byte_offset;
    use super::{Workspace, install_application_commands};
    use gpui_kit::{
        AppContext as _, Focusable as _, HeadlessAppContext, Keystroke, Size, assets, px,
    };
    use std::sync::Arc;

    let text_system = Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("IBM Plex Sans"));
    let mut cx =
        HeadlessAppContext::with_platform(text_system, Arc::new(assets::AllAssets), || Ok(None));
    cx.update(|app| {
        gpui_kit::init(app);
        // Same bindings as the real app, so Escape goes through
        // DismissOverlay exactly as it does in production.
        install_application_commands(app);
    });
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    let client = reqwest::Client::new();
    let handle = cx
        .open_window(Size::new(px(1440.), px(900.)), |window, cx| {
            let workspace = cx.new(|cx| {
                Workspace::new(
                    window,
                    cx,
                    runtime.handle().clone(),
                    client.clone(),
                    AppSettings::default(),
                )
            });
            workspace.update(cx, |workspace, cx| {
                workspace.add_document(
                    "Pet Store".to_string(),
                    None,
                    SAMPLE_DOCUMENT.to_string(),
                    "yaml",
                    window,
                    cx,
                );
                workspace.settings.vim_mode = true;
                let editor = workspace.active().expect("document").editor.clone();
                editor.update(cx, |state, cx| state.focus_handle(cx).focus(window, cx));
            });
            workspace
        })
        .expect("headless window");
    cx.run_until_parked();

    let dispatch = |cx: &mut HeadlessAppContext, key: &'static str| {
        cx.update_window(handle.into(), |_, window, cx| {
            window.dispatch_keystroke(Keystroke::parse(key).expect("keystroke"), cx);
        })
        .expect("dispatch");
    };
    #[derive(Debug)]
    struct VimSnapshot {
        /// The engine's cursor byte offset.
        engine: usize,
        /// The host caret as a byte offset. In visual mode this is the head
        /// of the selection, one past the inclusive Vim cursor.
        host: usize,
        text: String,
        insert: bool,
        visual: bool,
        /// The range the engine considers selected, and what the editor
        /// actually has selected.
        engine_selection: Option<std::ops::Range<usize>>,
        host_selection: std::ops::Range<usize>,
        /// The Vim command line and its prompt cursor, while it is open.
        command_line: Option<String>,
        command_line_cursor: Option<usize>,
    }
    let snapshot = |cx: &mut HeadlessAppContext| {
        cx.update(|app| {
            handle
                .read_with(app, |workspace, cx| {
                    let document = workspace.active().expect("document");
                    let editor = document.editor.read(cx);
                    let text = editor.value().to_string();
                    let host = position_to_byte_offset(&text, editor.cursor_position());
                    let summary = document.vim_engine.summary();
                    VimSnapshot {
                        engine: summary.cursor_offset,
                        host,
                        insert: summary.insert,
                        visual: summary.visual,
                        engine_selection: document.vim_engine.visual_range(&text),
                        host_selection: editor.selected_range(),
                        command_line: summary.command_line,
                        command_line_cursor: summary.command_line_cursor,
                        text,
                    }
                })
                .expect("snapshot")
        })
    };

    let initial = snapshot(&mut cx).engine;
    // Down is `j`: the engine moves and the host caret follows it exactly.
    dispatch(&mut cx, "down");
    let after_down = snapshot(&mut cx);
    assert_eq!(
        after_down.engine, after_down.host,
        "engine and host caret must agree after <Down>"
    );
    assert_eq!(
        after_down.text[..after_down.engine].matches('\n').count(),
        after_down.text[..initial].matches('\n').count() + 1,
        "<Down> moved exactly one line"
    );
    // Up is `k`: back to the start.
    dispatch(&mut cx, "up");
    assert_eq!(
        snapshot(&mut cx).engine,
        initial,
        "<Up> returns to the start"
    );

    // Visual mode extends through the engine like `vj`: the editor's
    // selection is exactly the engine's visual range.
    dispatch(&mut cx, "v");
    dispatch(&mut cx, "down");
    let visual = snapshot(&mut cx);
    assert!(
        visual.visual,
        "<Down> in visual mode keeps the selection alive"
    );
    assert_eq!(
        visual.engine_selection,
        Some(visual.host_selection.clone()),
        "visual <Down> mirrors the engine range into the editor"
    );
    assert!(
        visual.host_selection.end > visual.host_selection.start,
        "visual <Down> extended the selection"
    );
    dispatch(&mut cx, "escape");
    assert!(!snapshot(&mut cx).visual, "Escape leaves visual mode");

    // `d<Down>` deletes like `dj`.
    let before = snapshot(&mut cx).text;
    dispatch(&mut cx, "d");
    dispatch(&mut cx, "down");
    let after = snapshot(&mut cx).text;
    assert_eq!(
        before.matches('\n').count() - after.matches('\n').count(),
        2,
        "d<Down> is dj"
    );

    // The command line owns its arrows: they move the prompt cursor and
    // never touch the buffer.
    dispatch(&mut cx, ":");
    for key in ["s", "e", "t", "space", "n", "u"] {
        dispatch(&mut cx, key);
    }
    dispatch(&mut cx, "left");
    dispatch(&mut cx, "left");
    let prompt = snapshot(&mut cx);
    assert_eq!(prompt.command_line.as_deref(), Some(":set nu"));
    assert_eq!(
        prompt.command_line_cursor,
        Some(5),
        "two <Left> moved the prompt cursor"
    );
    assert_eq!(
        prompt.text, after,
        "command-line arrows never edit the buffer"
    );
    dispatch(&mut cx, "escape");

    // Insert mode keeps native caret movement and inserts no letter.
    dispatch(&mut cx, "i");
    let before = snapshot(&mut cx).text;
    dispatch(&mut cx, "down");
    let inserted = snapshot(&mut cx);
    assert!(inserted.insert, "<Down> in insert stays in insert");
    assert_eq!(before, inserted.text, "<Down> in insert inserts nothing");
    assert!(inserted.host > 0, "<Down> in insert still moves the caret");
}

/// Typing `:w<Enter>` in Vim mode must execute the Ex command through the
/// real GPUI keymap and save the active document instead of letting the
/// editor's `Enter` binding insert a newline.
#[test]
fn vim_colon_w_saves_current_document() {
    use super::{Workspace, install_application_commands};
    use gpui_kit::{
        AppContext as _, Focusable as _, HeadlessAppContext, Keystroke, Size, assets, px,
    };
    use std::sync::Arc;

    let temp_dir =
        std::env::temp_dir().join(format!("apiary-vim-save-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    fs::create_dir_all(&temp_dir).expect("temp dir");
    let file_path = temp_dir.join("spec.yaml");
    let initial = "openapi: 3.1.0\ninfo:\n  title: Original\n  version: 1.0.0\npaths: {}\n";
    fs::write(&file_path, initial).expect("seed file");

    let text_system = Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("IBM Plex Sans"));
    let mut cx =
        HeadlessAppContext::with_platform(text_system, Arc::new(assets::AllAssets), || Ok(None));
    cx.update(|app| {
        gpui_kit::init(app);
        install_application_commands(app);
    });
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    let client = reqwest::Client::new();
    let open_path = file_path.clone();
    let handle = cx
        .open_window(Size::new(px(1440.), px(900.)), |window, cx| {
            let workspace = cx.new(|cx| {
                Workspace::new(
                    window,
                    cx,
                    runtime.handle().clone(),
                    client.clone(),
                    AppSettings::default(),
                )
            });
            workspace.update(cx, |workspace, cx| {
                workspace.open_path(&open_path, window, cx);
                workspace.settings.vim_mode = true;
                let editor = workspace.active().expect("document").editor.clone();
                editor.update(cx, |state, cx| state.focus_handle(cx).focus(window, cx));
            });
            workspace
        })
        .expect("headless window");
    cx.run_until_parked();

    let dispatch = |cx: &mut HeadlessAppContext, key: &'static str| {
        cx.update_window(handle.into(), |_, window, cx| {
            window.dispatch_keystroke(Keystroke::parse(key).expect("keystroke"), cx);
        })
        .expect("dispatch");
    };
    let state = |cx: &mut HeadlessAppContext| {
        cx.update(|app| {
            handle
                .read_with(app, |workspace, cx| {
                    let document = workspace.active().expect("document");
                    let text = document.editor.read(cx).value().to_string();
                    let summary = document.vim_engine.summary();
                    (
                        text,
                        document.dirty,
                        summary.command_line,
                        summary.cursor_offset,
                    )
                })
                .expect("state")
        })
    };

    // Normal-mode Enter moves down a line without inserting a newline.
    dispatch(&mut cx, "enter");
    let (after_enter_text, dirty_after_enter, _, cursor_after_enter) = state(&mut cx);
    assert_eq!(
        after_enter_text, initial,
        "Normal-mode Enter must not edit text"
    );
    assert!(!dirty_after_enter);
    assert!(
        cursor_after_enter > 0,
        "Normal-mode Enter moves to the next line"
    );

    // Edit the buffer in Vim mode so the document becomes dirty.
    dispatch(&mut cx, "g");
    dispatch(&mut cx, "g");
    dispatch(&mut cx, "x");
    let (edited_text, dirty, _, _) = state(&mut cx);
    assert_eq!(edited_text, &initial[1..]);
    assert!(dirty, "editing marks the document dirty");

    // `:w<Enter>` closes the command line, writes the buffer to disk, and
    // clears the dirty flag without inserting a newline.
    dispatch(&mut cx, ":");
    dispatch(&mut cx, "w");
    assert_eq!(state(&mut cx).2.as_deref(), Some(":w"));
    dispatch(&mut cx, "enter");

    let (saved_text, dirty_after_save, cmdline_after_save, _) = state(&mut cx);
    assert_eq!(
        cmdline_after_save, None,
        "Enter submits and closes the command line"
    );
    assert_eq!(
        saved_text, edited_text,
        "Enter in cmdline must not insert a newline"
    );
    assert!(!dirty_after_save, ":w clears the dirty flag");
    assert_eq!(
        fs::read_to_string(&file_path).expect("read saved file"),
        edited_text,
        ":w writes the edited buffer to disk"
    );

    // Backspace edits the command line rather than the buffer (`:q<BS>w<Enter>`).
    dispatch(&mut cx, "x");
    let (edited_again, dirty_again, _, _) = state(&mut cx);
    assert!(dirty_again);
    dispatch(&mut cx, ":");
    dispatch(&mut cx, "q");
    dispatch(&mut cx, "backspace");
    dispatch(&mut cx, "w");
    assert_eq!(state(&mut cx).2.as_deref(), Some(":w"));
    dispatch(&mut cx, "enter");

    let (saved_again, dirty_final, cmdline_final, _) = state(&mut cx);
    assert_eq!(cmdline_final, None);
    assert_eq!(saved_again, edited_again);
    assert!(!dirty_final);
    assert_eq!(
        fs::read_to_string(&file_path).expect("read second save"),
        edited_again
    );

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn title_bar_drag_covers_entire_empty_bar() {
    use super::{Workspace, install_application_commands};
    use gpui_kit::{
        AppContext as _, HeadlessAppContext, Modifiers, MouseButton, MouseDownEvent,
        MouseMoveEvent, MouseUpEvent, PlatformInput, Size, assets, point, px,
    };
    use std::sync::Arc;

    let text_system = Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("IBM Plex Sans"));
    let mut cx =
        HeadlessAppContext::with_platform(text_system, Arc::new(assets::AllAssets), || Ok(None));
    cx.update(|app| {
        gpui_kit::init(app);
        install_application_commands(app);
    });
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    let client = reqwest::Client::new();
    let handle = cx
        .open_window(Size::new(px(1440.), px(900.)), |window, cx| {
            cx.new(|cx| {
                Workspace::new(
                    window,
                    cx,
                    runtime.handle().clone(),
                    client.clone(),
                    AppSettings::default(),
                )
            })
        })
        .expect("headless window");
    cx.run_until_parked();

    let drag_origin = |cx: &mut HeadlessAppContext| {
        cx.update(|app| {
            handle
                .read_with(app, |workspace, _| workspace.title_bar_drag_origin)
                .expect("read workspace")
        })
    };

    let mouse_down = |cx: &mut HeadlessAppContext, x: f32, y: f32| {
        cx.update_window(handle.into(), |_, window, cx| {
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position: point(px(x), px(y)),
                    modifiers: Modifiers::none(),
                    click_count: 1,
                    first_mouse: false,
                }),
                cx,
            );
        })
        .expect("mouse down");
    };

    let mouse_move = |cx: &mut HeadlessAppContext, x: f32, y: f32| {
        cx.update_window(handle.into(), |_, window, cx| {
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(x), px(y)),
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Modifiers::none(),
                }),
                cx,
            );
        })
        .expect("mouse move");
    };

    let mouse_up = |cx: &mut HeadlessAppContext, x: f32, y: f32| {
        cx.update_window(handle.into(), |_, window, cx| {
            window.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position: point(px(x), px(y)),
                    modifiers: Modifiers::none(),
                    click_count: 1,
                }),
                cx,
            );
        })
        .expect("mouse up");
    };

    // Left padding, wide empty tab area, right-side drag spacer, and top/bottom edges
    // should all arm dragging; small motion (<= 4px) keeps it armed and mouse up clears it.
    // (`TestWindow::start_window_move` is unimplemented in gpui's test platform, so we stay
    // within the 4px threshold here.)
    for (label, x, y) in [
        ("left padding", 3., 19.),
        ("empty tab area", 600., 19.),
        ("right drag spacer", 1200., 19.),
        ("top edge of title bar", 600., 2.),
        (
            "bottom edge of title bar",
            600.,
            crate::design::chrome::TAB_BAR - 3.,
        ),
    ] {
        mouse_down(&mut cx, x, y);
        assert_eq!(
            drag_origin(&mut cx),
            Some(point(px(x), px(y))),
            "{label} should arm title bar drag"
        );
        mouse_move(&mut cx, x + 2., y);
        assert_eq!(
            drag_origin(&mut cx),
            Some(point(px(x), px(y))),
            "{label} should stay armed within 4px deadzone"
        );
        mouse_up(&mut cx, x + 2., y);
        assert_eq!(
            drag_origin(&mut cx),
            None,
            "{label} should clear drag origin on mouse up"
        );
    }

    // Pressing a title bar button (e.g., close button on the far right) must not arm dragging.
    mouse_down(&mut cx, 1418., 19.);
    assert_eq!(
        drag_origin(&mut cx),
        None,
        "clicking a title bar button must not arm window drag"
    );
    mouse_up(&mut cx, 1418., 19.);
}

/// Returns whether a headless renderer is available for pixel tests.
///
/// Machines without Vulkan/GL support (for example containers with no GPU and
/// no software rasterizer such as Mesa's lavapipe) cannot render pixels, so
/// pixel-based tests skip with a warning instead of failing for an
/// environmental reason. Any other renderer error still fails the test.
fn headless_gpu_available(test_name: &str) -> bool {
    match gpui_platform::current_headless_renderer() {
        Ok(Some(_)) => true,
        Ok(None) => {
            eprintln!("skipping {test_name}: no headless renderer available");
            false
        }
        Err(error) => {
            let message = format!("{error:#}");
            if message.contains("No usable headless GPU adapter found")
                || message.contains("No GPU adapters found")
            {
                eprintln!("skipping {test_name}: {message}");
                false
            } else {
                panic!("headless renderer: {message}");
            }
        }
    }
}

/// Renders a matrix of workspace states to `target/ui-snapshots` through
/// GPUI's headless wgpu renderer. Set `APIARY_UI_SNAPSHOTS=1` to run; the
/// images are then inspected manually or diffed between runs.
fn renders_workspace_snapshots_inner() {
    use super::{PreviewSection, SettingsSection, Workspace, apply_theme_preset};
    use gpui_kit::{AppContext as _, Context, HeadlessAppContext, Size, Window, assets, px};
    use std::collections::HashSet;
    use std::sync::Arc;

    if std::env::var("APIARY_UI_SNAPSHOTS").is_err() {
        return;
    }
    if !headless_gpu_available("renders_workspace_snapshots") {
        return;
    }

    fn load_sample(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
        workspace.add_document(
            "Pet Store".to_string(),
            None,
            SAMPLE_DOCUMENT.to_string(),
            "yaml",
            window,
            cx,
        );
        let (document_id, generation) = {
            let document = &workspace.documents[workspace.active_document];
            (document.id, document.validation_generation)
        };
        let analysis = spec::analyze(SAMPLE_DOCUMENT, Format::Yaml, None, false);
        workspace.apply_analysis(document_id, generation, analysis, cx);
    }

    fn load_proto_sample(
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let source = r#"
syntax = "proto3";
package demo.v1;

// Greets callers.
service Greeter {
  // Says hello.
  rpc SayHello(HelloRequest) returns (HelloReply);
  // Uploads greetings.
  rpc UploadHellos(stream HelloRequest) returns (HelloReply);
}

message HelloRequest { string name = 1; }
message HelloReply { string message = 1; }
"#;
        workspace.add_document(
            "demo.proto".to_string(),
            None,
            source.to_string(),
            "proto",
            window,
            cx,
        );
        let (document_id, generation) = {
            let document = &workspace.documents[workspace.active_document];
            (document.id, document.validation_generation)
        };
        let analysis = crate::proto::analyze(source, None, &[]);
        workspace.apply_proto_analysis(document_id, generation, analysis, cx);
    }

    fn load_graphql_sample(
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let source = r#"# @server https://api.example.com/graphql
"""A small bookstore API."""
type Query {
  "Look up a book by id."
  book(id: ID!): Book
  books(first: Int = 10, filter: BookFilter): [Book!]!
}

type Mutation {
  addBook(input: AddBookInput!): Book!
}

type Book {
  id: ID!
  title: String!
  author: Author
  genres: [Genre!]!
}

type Author { name: String! }
enum Genre { FICTION HISTORY SCIENCE }
input BookFilter { title: String genre: Genre }
input AddBookInput { title: String! author: String }
"#;
        workspace.add_document(
            "bookstore.graphql".to_string(),
            None,
            source.to_string(),
            crate::graphql::LANGUAGE,
            window,
            cx,
        );
        let (document_id, generation) = {
            let document = &workspace.documents[workspace.active_document];
            (document.id, document.validation_generation)
        };
        let analysis = crate::graphql::analyze(source, Format::Yaml);
        workspace.apply_analysis(document_id, generation, analysis, cx);
    }

    fn parse_rgb_hex(value: &str) -> Option<(u8, u8, u8)> {
        let hex = value.strip_prefix('#')?;
        if hex.len() < 6 {
            return None;
        }
        Some((
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
        ))
    }

    fn vim_key(
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
        key: &str,
        control: bool,
    ) {
        let keystroke = gpui_kit::Keystroke {
            key: key.to_string(),
            modifiers: gpui_kit::Modifiers {
                control,
                ..Default::default()
            },
            ..Default::default()
        };
        workspace.on_editor_key_down(
            &gpui_kit::KeyDownEvent {
                keystroke,
                is_held: false,
                prefer_character_input: true,
            },
            window,
            cx,
        );
    }

    fn capture(
        cx: &mut HeadlessAppContext,
        name: &str,
        size: (f32, f32),
        preset: ThemePreset,
        runtime: &tokio::runtime::Runtime,
        client: &reqwest::Client,
        seed: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>),
    ) {
        cx.update(|app| apply_theme_preset(app, preset));
        let handle = cx
            .open_window(Size::new(px(size.0), px(size.1)), |window, cx| {
                let workspace = cx.new(|cx| {
                    Workspace::new(
                        window,
                        cx,
                        runtime.handle().clone(),
                        client.clone(),
                        AppSettings::default(),
                    )
                });
                workspace.update(cx, |workspace, cx| seed(workspace, window, cx));
                workspace
            })
            .expect("headless window");
        cx.run_until_parked();
        let image = cx.capture_screenshot(handle.into()).expect("screenshot");
        let scale = image.width() as f32 / size.0;
        assert!(scale >= 1.0, "{name}: unexpected scale {scale}");
        assert_eq!(
            image.height(),
            (size.1 * scale).round() as u32,
            "{name}: render does not match the requested aspect ratio"
        );
        let distinct = image
            .pixels()
            .map(|pixel| pixel.0)
            .collect::<HashSet<_>>()
            .len();
        assert!(distinct > 20, "{name}: looks blank ({distinct} colors)");

        // The dominant pixel must be one of the theme's main surfaces,
        // proving the preset was actually applied to this render. Overlay
        // frames intentionally dim the surface.
        let expect_surface =
            !name.starts_with("shortcuts-overlay") && !name.starts_with("quick-jump");
        let config = preset.config();
        let mut expected = Vec::new();
        if let Some(background) = config.colors.background.as_deref().and_then(parse_rgb_hex) {
            expected.push(background);
        }
        if let Some(muted) = config.colors.muted.as_deref().and_then(parse_rgb_hex) {
            expected.push(muted);
        }
        if let Some(editor) = config
            .highlight
            .as_ref()
            .and_then(|highlight| highlight.editor_background)
        {
            let editor = gpui_kit::Rgba::from(editor);
            expected.push((
                (editor.r * 255.).round() as u8,
                (editor.g * 255.).round() as u8,
                (editor.b * 255.).round() as u8,
            ));
        }
        let mut counts = std::collections::HashMap::new();
        for pixel in image.pixels() {
            *counts.entry(pixel.0).or_insert(0usize) += 1;
        }
        let dominant = counts
            .into_iter()
            .max_by_key(|(_, count)| *count)
            .map(|(rgba, _)| rgba)
            .expect("pixels");
        let close = |a: u8, b: u8| (a as i32 - b as i32).abs() <= 8;
        assert!(
            !expect_surface
                || expected.iter().any(|candidate| {
                    close(dominant[0], candidate.0)
                        && close(dominant[1], candidate.1)
                        && close(dominant[2], candidate.2)
                }),
            "{name}: dominant color {:?} matches none of the theme surfaces {expected:?}",
            &dominant[..3]
        );
        image
            .save(format!("target/ui-snapshots/{name}.png"))
            .expect("save snapshot");
    }

    let text_system = Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("IBM Plex Sans"));
    let mut cx = HeadlessAppContext::with_platform(
        text_system,
        Arc::new(assets::AllAssets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    let client = reqwest::Client::new();
    std::fs::create_dir_all("target/ui-snapshots").expect("snapshot dir");

    // Welcome screen and title bar, wide and narrow, in two themes.
    capture(
        &mut cx,
        "welcome-vscode-dark",
        (1440., 900.),
        ThemePreset::VscodeDark,
        &runtime,
        &client,
        |_, _, _| {},
    );
    capture(
        &mut cx,
        "welcome-narrow-nord-light",
        (900., 700.),
        ThemePreset::NordLight,
        &runtime,
        &client,
        |_, _, _| {},
    );

    // Editor + preview with a loaded spec.
    capture(
        &mut cx,
        "preview-endpoints-vscode-dark",
        (1440., 900.),
        ThemePreset::VscodeDark,
        &runtime,
        &client,
        load_sample,
    );
    capture(
        &mut cx,
        "preview-schemas-gruvbox-light",
        (1440., 900.),
        ThemePreset::GruvboxLight,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            workspace.preview_section = PreviewSection::Schemas;
        },
    );
    capture(
        &mut cx,
        "preview-history-dracula",
        (1440., 900.),
        ThemePreset::Dracula,
        &runtime,
        &client,
        |workspace, _, _| {
            workspace.request_history = vec![
                RequestHistoryEntry {
                    method: "GET".into(),
                    url: "https://petstore.example.com/pets".into(),
                    status: "200".into(),
                    timestamp: 1_700_000_000,
                    operation_path: "/pets".into(),
                    ..Default::default()
                },
                RequestHistoryEntry {
                    method: "POST".into(),
                    url: "https://petstore.example.com/pets".into(),
                    status: "422".into(),
                    timestamp: 1_700_000_600,
                    operation_path: "/pets".into(),
                    ..Default::default()
                },
            ];
            workspace.preview_section = PreviewSection::History;
        },
    );

    // Vim cursor and visual modes.
    capture(
        &mut cx,
        "vim-normal-vscode-dark",
        (1440., 900.),
        ThemePreset::VscodeDark,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            workspace.settings.vim_mode = true;
            vim_key(workspace, window, cx, "G", false);
            vim_key(workspace, window, cx, "l", false);
        },
    );
    capture(
        &mut cx,
        "vim-visual-block-tokyo-night",
        (1440., 900.),
        ThemePreset::TokyoNight,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            workspace.settings.vim_mode = true;
            vim_key(workspace, window, cx, "v", true);
            vim_key(workspace, window, cx, "j", false);
            vim_key(workspace, window, cx, "l", false);
        },
    );
    capture(
        &mut cx,
        "vim-replace-nord-light",
        (1440., 900.),
        ThemePreset::NordLight,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            workspace.settings.vim_mode = true;
            vim_key(workspace, window, cx, "R", false);
            vim_key(workspace, window, cx, "x", false);
        },
    );

    // Settings and the request (Try it out) tab.
    capture(
        &mut cx,
        "settings-appearance-catppuccin",
        (1440., 900.),
        ThemePreset::Catppuccin,
        &runtime,
        &client,
        |workspace, _, _| {
            workspace.settings_tab_open = true;
            workspace.settings_tab_active = true;
            workspace.settings_section = SettingsSection::Appearance;
        },
    );
    capture(
        &mut cx,
        "request-tab-ayu-dark",
        (1440., 900.),
        ThemePreset::AyuDark,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            let document_id = workspace.documents[workspace.active_document].id;
            workspace.open_request_tab(document_id, 0, window, cx);
        },
    );
    capture(
        &mut cx,
        "request-tab-vscode-dark",
        (1440., 900.),
        ThemePreset::VscodeDark,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            let document_id = workspace.documents[workspace.active_document].id;
            workspace.open_request_tab(document_id, 0, window, cx);
        },
    );
    capture(
        &mut cx,
        "request-tab-vscode-light",
        (1440., 900.),
        ThemePreset::VscodeLight,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            let document_id = workspace.documents[workspace.active_document].id;
            workspace.open_request_tab(document_id, 0, window, cx);
        },
    );
    capture(
        &mut cx,
        "preview-graphql-vscode-dark",
        (1440., 900.),
        ThemePreset::VscodeDark,
        &runtime,
        &client,
        load_graphql_sample,
    );
    capture(
        &mut cx,
        "request-tab-graphql-vscode-dark",
        (1440., 900.),
        ThemePreset::VscodeDark,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_graphql_sample(workspace, window, cx);
            let document_id = workspace.documents[workspace.active_document].id;
            workspace.open_request_tab(document_id, 0, window, cx);
            if let Some(tab) = workspace.request_tabs.last_mut() {
                tab.section = super::RequestSection::Body;
            }
        },
    );
    capture(
        &mut cx,
        "preview-grpc-vscode-dark",
        (1440., 900.),
        ThemePreset::VscodeDark,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_proto_sample(workspace, window, cx);
        },
    );
    capture(
        &mut cx,
        "request-tab-grpc-vscode-dark",
        (1440., 900.),
        ThemePreset::VscodeDark,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_proto_sample(workspace, window, cx);
            let document_id = workspace.documents[workspace.active_document].id;
            workspace.open_request_tab(document_id, 0, window, cx);
        },
    );
    capture(
        &mut cx,
        "request-tab-grpc-streaming-vscode-dark",
        (1440., 900.),
        ThemePreset::VscodeDark,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_proto_sample(workspace, window, cx);
            let document_id = workspace.documents[workspace.active_document].id;
            workspace.open_request_tab(document_id, 1, window, cx);
            let tab_id = workspace.request_tabs[0].id;
            workspace.request_tabs[0].section = super::RequestSection::Body;
            workspace.queue_grpc_message(tab_id, cx);
        },
    );
    capture(
        &mut cx,
        "request-tab-high-contrast",
        (1440., 900.),
        ThemePreset::HighContrast,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            let document_id = workspace.documents[workspace.active_document].id;
            workspace.open_request_tab(document_id, 0, window, cx);
        },
    );

    // Keyboard shortcuts overlay.
    capture(
        &mut cx,
        "shortcuts-overlay-tokyo-night",
        (1440., 900.),
        ThemePreset::TokyoNight,
        &runtime,
        &client,
        |workspace, _, _| {
            workspace.shortcuts_open = true;
        },
    );

    // Quick Jump overlay with sample endpoints, schemas, tabs, and commands.
    capture(
        &mut cx,
        "quick-jump-tokyo-night",
        (1440., 900.),
        ThemePreset::TokyoNight,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            workspace.quick_jump_open = true;
        },
    );

    // Problems panel open with one validation problem.
    capture(
        &mut cx,
        "problems-panel-nord-light",
        (1440., 900.),
        ThemePreset::NordLight,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            workspace.diagnostics_open = true;
            if let Some(document) = workspace.documents.get_mut(workspace.active_document) {
                document.validation_state = super::ValidationState::Problems;
                document.spec_diagnostics = vec![spec::Diagnostic {
                    severity: spec::Severity::Error,
                    message: "Missing required property `info`".to_string(),
                    pointer: Some("/info".to_string()),
                    range: spec::SourceRange {
                        start_line: 0,
                        start_column: 0,
                        end_line: 0,
                        end_column: 12,
                    },
                }];
            }
        },
    );

    // Wide toolbar with unsaved changes: the Save control is emphasized.
    capture(
        &mut cx,
        "toolbar-wide-dirty-vscode-dark",
        (1440., 900.),
        ThemePreset::VscodeDark,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            if let Some(document) = workspace.documents.first_mut() {
                document.dirty = true;
            }
        },
    );

    // Settings · Editor section.
    capture(
        &mut cx,
        "settings-editor-catppuccin",
        (1440., 900.),
        ThemePreset::Catppuccin,
        &runtime,
        &client,
        |workspace, _, _| {
            workspace.settings_tab_open = true;
            workspace.settings_tab_active = true;
            workspace.settings_section = SettingsSection::Editor;
        },
    );

    // Request tab showing a failed request.
    capture(
        &mut cx,
        "request-tab-error-ayu-dark",
        (1440., 900.),
        ThemePreset::AyuDark,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            let document_id = workspace.documents[workspace.active_document].id;
            workspace.open_request_tab(document_id, 0, window, cx);
            workspace.request_result = "Request failed: connection refused".to_string();
            workspace.request_result_document = Some(document_id);
            workspace.request_result_operation = Some(0);
        },
    );

    // Pseudo-locale frame: every mapped string is wrapped, so raw English
    // literals stand out during review.
    capture(
        &mut cx,
        "pseudo-locale-endpoints-vscode-dark",
        (1440., 900.),
        ThemePreset::VscodeDark,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            workspace.settings.ui_language = "pseudo".to_string();
        },
    );

    // Narrow split view falls back to the pane switcher.
    capture(
        &mut cx,
        "narrow-pane-switcher-tokyo-night",
        (900., 700.),
        ThemePreset::TokyoNight,
        &runtime,
        &client,
        load_sample,
    );

    // Editor toolbar tiers: compact (icons only) and overflow (secondary
    // actions in the ellipsis menu). Wide is covered by the preview shots.
    capture(
        &mut cx,
        "toolbar-compact-nord-light",
        (520., 700.),
        ThemePreset::NordLight,
        &runtime,
        &client,
        load_sample,
    );
    capture(
        &mut cx,
        "toolbar-overflow-vscode-dark",
        (340., 700.),
        ThemePreset::VscodeDark,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            if let Some(document) = workspace.documents.get_mut(workspace.active_document) {
                document.validation_state = super::ValidationState::Problems;
                document.spec_diagnostics = vec![spec::Diagnostic {
                    severity: spec::Severity::Error,
                    message: "Missing required property `info`".to_string(),
                    pointer: Some("/info".to_string()),
                    range: spec::SourceRange {
                        start_line: 0,
                        start_column: 0,
                        end_line: 0,
                        end_column: 12,
                    },
                }];
            }
        },
    );

    // Breadcrumb on a symbol line (operation trail + method badge).
    capture(
        &mut cx,
        "editor-toolbar-breadcrumb-vscode-dark",
        (1440., 900.),
        ThemePreset::VscodeDark,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            let (line, editor) = {
                let document = &workspace.documents[workspace.active_document];
                let line = document
                    .spec_locations
                    .iter()
                    .find(|(pointer, _)| pointer.starts_with("/paths/"))
                    .map(|(_, range)| range.start_line)
                    .unwrap_or(0);
                (line, document.editor.clone())
            };
            let position = gpui_kit::base::input::Position::new(line as u32, 0);
            editor.update(cx, |state, cx| {
                state.set_cursor_position(position, window, cx);
            });
        },
    );

    // Unsaved edits: Save is emphasized and labeled.
    capture(
        &mut cx,
        "editor-toolbar-dirty-vscode-dark",
        (1440., 900.),
        ThemePreset::VscodeDark,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            if let Some(document) = workspace.documents.get_mut(workspace.active_document) {
                document.dirty = true;
            }
        },
    );

    // Untitled document: Save routes to Save As, so the control says so.
    capture(
        &mut cx,
        "editor-toolbar-untitled-nord-light",
        (1440., 900.),
        ThemePreset::NordLight,
        &runtime,
        &client,
        |workspace, _, _| {
            workspace.welcome_screen = false;
        },
    );

    // Compact title bar with many tabs: pills tighten and the strip
    // overflows horizontally instead of squeezing the actions cluster.
    capture(
        &mut cx,
        "many-tabs-compact-vscode-dark",
        (900., 700.),
        ThemePreset::VscodeDark,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            for index in 0..8 {
                workspace.add_document(
                    format!("Document {index}"),
                    None,
                    SAMPLE_DOCUMENT.to_string(),
                    "yaml",
                    window,
                    cx,
                );
            }
            let document_id = workspace.documents[workspace.active_document].id;
            workspace.open_request_tab(document_id, 0, window, cx);
        },
    );

    // Compact request tab: the method badge collapses to a colored dot.
    capture(
        &mut cx,
        "request-tab-narrow-vscode-dark",
        (900., 700.),
        ThemePreset::VscodeDark,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            let document_id = workspace.documents[workspace.active_document].id;
            workspace.open_request_tab(document_id, 0, window, cx);
        },
    );

    // Window controls forced to the right: the actions cluster swaps sides.
    capture(
        &mut cx,
        "window-controls-right-vscode-light",
        (1440., 900.),
        ThemePreset::VscodeLight,
        &runtime,
        &client,
        |workspace, window, cx| {
            workspace.settings.window_controls_position = TabCloseButtonPosition::Right;
            load_sample(workspace, window, cx);
        },
    );

    // Dirty document tab next to the open settings tab.
    capture(
        &mut cx,
        "title-bar-dirty-settings-vscode-dark",
        (1440., 900.),
        ThemePreset::VscodeDark,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            if let Some(document) = workspace.documents.first_mut() {
                document.dirty = true;
            }
            workspace.settings_tab_open = true;
            workspace.settings_tab_active = true;
            workspace.settings_section = SettingsSection::Appearance;
        },
    );

    // In-flight request tab: the spinner replaces the static activity icon.
    capture(
        &mut cx,
        "request-tab-in-flight-tokyo-night",
        (1440., 900.),
        ThemePreset::TokyoNight,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            let document_id = workspace.documents[workspace.active_document].id;
            workspace.open_request_tab(document_id, 0, window, cx);
            if let Some(tab) = workspace.request_tabs.first_mut() {
                tab.sse_streaming = true;
            }
        },
    );

    // Status bar with a finished response: HTTP chip, env switcher, send hint.
    capture(
        &mut cx,
        "status-bar-request-vscode-dark",
        (1440., 900.),
        ThemePreset::VscodeDark,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            let document_id = workspace.documents[workspace.active_document].id;
            workspace.open_request_tab(document_id, 0, window, cx);
            if let Some(tab) = workspace.request_tabs.first_mut() {
                tab.request_result =
                    "HTTP 200 OK · 12 ms · 34 bytes\ncontent-type: application/json\n\n{\"ok\":true}"
                        .to_string();
            }
        },
    );

    // Narrow status bar while a request runs.
    capture(
        &mut cx,
        "status-bar-in-flight-narrow-vscode-light",
        (900., 700.),
        ThemePreset::VscodeLight,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            let document_id = workspace.documents[workspace.active_document].id;
            workspace.open_request_tab(document_id, 0, window, cx);
            if let Some(tab) = workspace.request_tabs.first_mut() {
                tab.sse_streaming = true;
            }
        },
    );

    // Narrow status bar in Vim mode with a long message: low-priority items
    // shed while the mode pill and cursor position stay.
    capture(
        &mut cx,
        "status-bar-vim-narrow-vscode-light",
        (900., 700.),
        ThemePreset::VscodeLight,
        &runtime,
        &client,
        |workspace, window, cx| {
            load_sample(workspace, window, cx);
            workspace.settings.vim_mode = true;
            workspace.status =
                "A deliberately long status message that has to truncate at narrow widths"
                    .to_string();
        },
    );
}

#[test]
fn renders_workspace_snapshots() {
    if std::env::var("APIARY_UI_SNAPSHOTS").is_err() {
        return;
    }
    // Deep element trees overflow the default test stack in debug builds.
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(renders_workspace_snapshots_inner)
        .expect("spawn snapshot thread")
        .join()
        .expect("snapshot matrix");
}

#[test]
fn toolbar_tier_follows_centralized_breakpoints() {
    use super::views::{ToolbarTier, toolbar_tier};
    use crate::design::breakpoint;

    assert_eq!(toolbar_tier(0.), ToolbarTier::Overflow);
    assert_eq!(
        toolbar_tier(breakpoint::TOOLBAR_OVERFLOW - 0.5),
        ToolbarTier::Overflow
    );
    assert_eq!(
        toolbar_tier(breakpoint::TOOLBAR_OVERFLOW),
        ToolbarTier::Compact
    );
    assert_eq!(
        toolbar_tier(breakpoint::COMPACT_TOOLBAR - 0.5),
        ToolbarTier::Compact
    );
    assert_eq!(toolbar_tier(breakpoint::COMPACT_TOOLBAR), ToolbarTier::Wide);
    assert_eq!(toolbar_tier(1440.), ToolbarTier::Wide);
}

#[test]
fn curl_command_escapes_arguments_and_redacts_auth() {
    use super::views::build_curl_command;

    let cmd = build_curl_command(
        "post",
        "https://api.example.com/v1/pets?tag=cat's",
        &[("X-Trace".to_string(), "abc".to_string())],
        "application/json",
        "bearer",
        "",
        r#"{"name":"Milo"}"#,
    );
    assert!(cmd.starts_with("curl -X POST "));
    assert!(cmd.contains("cat'\\''s"));
    assert!(cmd.contains("-H 'X-Trace: abc'"));
    assert!(cmd.contains("-H 'Authorization: Bearer <token>'"));
    assert!(cmd.contains("-H 'Content-Type: application/json'"));
    assert!(cmd.contains("--data-raw '{\"name\":\"Milo\"}'"));
}

#[test]
fn settings_normalize_indent_size_and_format_json_with_four_spaces() {
    use super::settings::{AppSettings, normalize_settings};
    use crate::formats::format_document_contents_with_indent;

    let mut settings = AppSettings::default();
    assert_eq!(settings.indent_size, 2);
    assert!(settings.word_wrap);
    assert!(!settings.follow_cursor);

    settings.indent_size = 3;
    assert_eq!(normalize_settings(settings.clone()).indent_size, 2);
    settings.indent_size = 8;
    assert_eq!(normalize_settings(settings).indent_size, 4);

    let formatted =
        format_document_contents_with_indent(r#"{"openapi":"3.1.0"}"#, "json", 4).unwrap();
    assert!(formatted.contains("\n    \"openapi\": \"3.1.0\"\n"));

    let yaml_four =
        format_document_contents_with_indent("openapi: 3.1.0\ninfo:\n  title: Demo\n", "yaml", 4)
            .unwrap();
    assert!(yaml_four.contains("    title: Demo"));
    assert!(crate::formats::has_yaml_comments(
        "# header comment\nopenapi: 3.1.0\n"
    ));
    assert!(!crate::formats::has_yaml_comments(
        "openapi: 3.1.0\n$ref: '#/components/schemas/Pet'\n"
    ));
}

#[test]
fn settings_normalize_environments_and_http_client_options() {
    let mut settings = AppSettings::default();
    assert!(settings.follow_redirects);
    assert!(!settings.allow_insecure_localhost_tls);
    settings.environments.clear();
    settings.active_environment = "Missing".to_string();
    let normalized = normalize_settings(settings);
    assert!(!normalized.environments.is_empty());
    assert_eq!(
        normalized.active_environment,
        normalized.environments[0].name
    );
    assert!(build_http_client(&normalized, false).is_ok());
    assert!(build_http_client(&normalized, true).is_ok());
    assert!(build_streaming_http_client(&normalized, false).is_ok());
    assert!(build_streaming_http_client(&normalized, true).is_ok());
}

#[test]
fn format_reqwest_error_preserves_cause_without_leaking_url() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    // Bind and drop a listener on localhost to obtain a port that refuses connections.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("ephemeral port");
    let port = listener.local_addr().expect("local addr").port();
    drop(listener);

    let client =
        build_streaming_http_client(&AppSettings::default(), false).expect("streaming client");
    let secret_url = format!("http://127.0.0.1:{port}/health?api_key=super-secret-value");
    let error = runtime
        .block_on(client.get(&secret_url).send())
        .expect_err("closed port must fail");
    let formatted = format_reqwest_error(error);
    assert!(
        !formatted.contains("super-secret-value"),
        "formatted error leaked query secret: {formatted}"
    );
    assert!(
        formatted.contains("error sending request")
            && formatted.len() > "error sending request".len(),
        "formatted error should include underlying cause, got: {formatted}"
    );
}

#[test]
fn multi_language_snippets_include_fetch_go_rust_and_redact_secrets() {
    let doc = serde_json::json!({
        "openapi": "3.1.0",
        "info": {"title": "Demo", "version": "1.0.0"},
        "servers": [{"url": "https://api.example.com"}],
        "paths": {
            "/items": {
                "post": {
                    "summary": "Create item",
                    "responses": {"201": {"description": "Created"}}
                }
            }
        }
    });
    let op = &crate::api::operations(&doc)[0];
    let built = crate::api::build_request_with_extras(
        op,
        "https://api.example.com",
        "{}",
        r#"{"name":"widget"}"#,
        "application/json",
        crate::api::AuthInput::Bearer("top-secret-token"),
        crate::api::RequestExtras::default(),
    )
    .unwrap();
    let snippets = crate::api::request_snippets(&built);
    let langs: Vec<&str> = snippets.iter().map(|(lang, _)| *lang).collect();
    assert!(langs.contains(&"curl"));
    assert!(langs.contains(&"Fetch (JS)"));
    assert!(langs.contains(&"Python"));
    assert!(langs.contains(&"Go"));
    assert!(langs.contains(&"Rust"));
    assert!(langs.contains(&"PowerShell"));
    for (_, code) in &snippets {
        assert!(!code.contains("top-secret-token"));
        assert!(code.contains("<REDACTED>"));
    }
}

#[test]
fn parses_cli_startup_arguments_and_file_uris() {
    use super::{CliAction, StartupTarget, parse_startup_args};
    use std::path::PathBuf;

    let (file_uri, file_path) = if cfg!(target_os = "windows") {
        ("file:///C:/tmp/demo.yaml", r"C:\tmp\demo.yaml")
    } else {
        ("file:///tmp/demo.yaml", "/tmp/demo.yaml")
    };
    assert_eq!(parse_startup_args(["--help"]), CliAction::Help);
    assert_eq!(parse_startup_args(["-V"]), CliAction::Version);
    assert_eq!(
        parse_startup_args([
            "-psn_0_12345",
            "specs/petstore.yaml",
            "https://example.com/openapi.json",
            file_uri,
            "--",
            "-literal.yaml",
        ]),
        CliAction::Run(vec![
            StartupTarget::File(PathBuf::from("specs/petstore.yaml")),
            StartupTarget::Url("https://example.com/openapi.json".to_string()),
            StartupTarget::File(PathBuf::from(file_path)),
            StartupTarget::File(PathBuf::from("-literal.yaml")),
        ])
    );
}

#[test]
fn separate_editor_theme_paints_distinct_editor_background() {
    use super::{Workspace, apply_theme_preset};
    use crate::theme::ThemePreset;
    use gpui_kit::{AppContext as _, HeadlessAppContext, Size, assets, px};
    use std::sync::Arc;

    // Deep element trees can exceed the default test thread stack in debug builds.
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(|| {
            if !headless_gpu_available("separate_editor_theme_paints_distinct_editor_background") {
                return;
            }
            let text_system = Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("IBM Plex Sans"));
            let mut cx = HeadlessAppContext::with_platform(
                text_system,
                Arc::new(assets::AllAssets),
                gpui_platform::current_headless_renderer,
            );
            cx.update(|app| {
                gpui_kit::init(app);
                apply_theme_preset(app, ThemePreset::VscodeDark);
            });
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            let client = reqwest::Client::new();
            let handle = cx
                .open_window(Size::new(px(1200.), px(800.)), |window, cx| {
                    let workspace = cx.new(|cx| {
                        Workspace::new(
                            window,
                            cx,
                            runtime.handle().clone(),
                            client.clone(),
                            AppSettings::default(),
                        )
                    });
                    workspace.update(cx, |workspace, cx| {
                        workspace.add_document(
                            "Pet Store".to_string(),
                            None,
                            SAMPLE_DOCUMENT.to_string(),
                            "yaml",
                            window,
                            cx,
                        );
                        workspace.on_select_editor_theme(Some(ThemePreset::GruvboxLight), cx);
                    });
                    workspace
                })
                .expect("headless window");
            cx.run_until_parked();
            let image = cx.capture_screenshot(handle.into()).expect("screenshot");
            let close = |a: u8, b: u8| (a as i32 - b as i32).abs() <= 10;
            // Gruvbox Light editor background is #fbf1c7 (251, 241, 199).
            let gruvbox_light_pixels = image
                .pixels()
                .filter(|p| close(p.0[0], 251) && close(p.0[1], 241) && close(p.0[2], 199))
                .count();
            // VS Code Dark chrome/preview background is #1f1f1f (31, 31, 31) or #181818 (24, 24, 24).
            let dark_chrome_pixels = image
                .pixels()
                .filter(|p| p.0[0] < 45 && p.0[1] < 45 && p.0[2] < 45)
                .count();
            assert!(
                gruvbox_light_pixels > 50_000,
                "expected Gruvbox Light editor background pixels, found {gruvbox_light_pixels}"
            );
            assert!(
                dark_chrome_pixels > 50_000,
                "expected VS Code Dark interface pixels outside editor, found {dark_chrome_pixels}"
            );
        })
        .expect("spawn thread")
        .join()
        .expect("editor theme pixel test");
}

#[test]
fn format_response_metric_formats_bytes_and_durations() {
    use crate::response::format_response_metric;

    assert_eq!(format_response_metric("420 ms"), ("420 ms".into(), None));
    assert_eq!(
        format_response_metric("1736 ms"),
        ("1.74 s".into(), Some("1736 ms".into()))
    );
    assert_eq!(format_response_metric("512 bytes"), ("512 B".into(), None));
    assert_eq!(
        format_response_metric("48845 bytes"),
        ("47.7 KB".into(), Some("48845 bytes".into()))
    );
    assert_eq!(
        format_response_metric("at least 2097152 bytes"),
        ("≥ 2.0 MB".into(), Some("at least 2097152 bytes".into()))
    );
    assert_eq!(
        format_response_metric("Streaming…"),
        ("Streaming…".into(), None)
    );
}

#[test]
fn tokenize_url_preview_highlights_placeholders_and_query() {
    use super::views::request_tab::{UrlSegmentKind, tokenize_url_preview};

    let tokens =
        tokenize_url_preview("https://{{host}}/pet/{petId}?status=available&tag={{myTag}}");
    assert_eq!(
        tokens,
        vec![
            (UrlSegmentKind::Plain, "https://".into()),
            (UrlSegmentKind::UnresolvedVar, "{{host}}".into()),
            (UrlSegmentKind::Plain, "/pet/".into()),
            (UrlSegmentKind::UnresolvedPathParam, "{petId}".into()),
            (UrlSegmentKind::QueryPunct, "?".into()),
            (UrlSegmentKind::QueryKey, "status".into()),
            (UrlSegmentKind::QueryPunct, "=".into()),
            (UrlSegmentKind::QueryValue, "available".into()),
            (UrlSegmentKind::QueryPunct, "&".into()),
            (UrlSegmentKind::QueryKey, "tag".into()),
            (UrlSegmentKind::QueryPunct, "=".into()),
            (UrlSegmentKind::UnresolvedVar, "{{myTag}}".into()),
        ]
    );
}
