//! Application settings: model, persistence and settings actions.

use super::*;

/// Serde default for settings that opt into new behavior when absent from an
/// older settings file.
fn default_true() -> bool {
    true
}

/// Serde default for the Vim mapping timeout (milliseconds).
fn default_vim_timeout() -> u64 {
    1000
}

/// Serde default for editor indentation width (spaces).
fn default_indent_size() -> u8 {
    2
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct EnvironmentProfile {
    pub name: String,
    pub variables: Vec<(String, String)>,
}

fn default_environments() -> Vec<EnvironmentProfile> {
    vec![
        EnvironmentProfile {
            name: "Local".to_string(),
            variables: Vec::new(),
        },
        EnvironmentProfile {
            name: "Staging".to_string(),
            variables: Vec::new(),
        },
        EnvironmentProfile {
            name: "Production".to_string(),
            variables: Vec::new(),
        },
    ]
}

fn default_active_environment() -> String {
    "Local".to_string()
}

pub(crate) fn build_http_client(
    settings: &AppSettings,
    insecure_tls: bool,
) -> Result<reqwest::Client, reqwest::Error> {
    let build = |native_certs: bool| {
        let redirect = if settings.follow_redirects {
            reqwest::redirect::Policy::default()
        } else {
            reqwest::redirect::Policy::none()
        };
        reqwest::Client::builder()
            .timeout(Duration::from_secs(settings.request_timeout_seconds))
            .redirect(redirect)
            .danger_accept_invalid_certs(insecure_tls)
            .tls_built_in_native_certs(native_certs)
            .build()
    };
    build(true).or_else(|_| build(false))
}

pub(crate) fn build_streaming_http_client(
    settings: &AppSettings,
    insecure_tls: bool,
) -> Result<reqwest::Client, reqwest::Error> {
    let build = |native_certs: bool| {
        let redirect = if settings.follow_redirects {
            reqwest::redirect::Policy::default()
        } else {
            reqwest::redirect::Policy::none()
        };
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(settings.request_timeout_seconds))
            .redirect(redirect)
            .danger_accept_invalid_certs(insecure_tls)
            .tls_built_in_native_certs(native_certs)
            .build()
    };
    build(true).or_else(|_| build(false))
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct AppSettings {    pub dark_theme: bool,
    pub theme_preset: String,
    /// Code-editor theme preset id; empty follows the interface theme.
    pub editor_theme_preset: String,
    pub vim_mode: bool,
    /// Insert-mode Ctrl chords go to Vim instead of the editor's GUI
    /// shortcuts (clipboard chords are always kept by the host).
    #[serde(default = "default_true")]
    pub vim_owns_ctrl_keys: bool,
    /// How long an ambiguous mapping prefix waits before settling.
    #[serde(default = "default_vim_timeout")]
    pub vim_timeout_ms: u64,
    pub show_line_numbers: bool,
    #[serde(default = "default_true")]
    pub word_wrap: bool,
    #[serde(default = "default_indent_size")]
    pub indent_size: u8,
    pub editor_font_size: u8,
    pub editor_line_spacing_percent: u8,
    /// Interface font family; empty follows the active theme's default.
    #[serde(default)]
    pub ui_font_family: String,
    /// Code font family for editors; empty follows the active theme's default.
    #[serde(default)]
    pub editor_font_family: String,
    pub ui_language: String,
    #[serde(default)]
    pub window_controls_position: TabCloseButtonPosition,
    #[serde(default)]
    pub tab_close_button_position: TabCloseButtonPosition,
    pub show_preview: bool,
    pub follow_cursor: bool,
    /// Tighter row heights in lists and request tables.
    #[serde(default)]
    pub compact_rows: bool,
    pub recent_files: Vec<PathBuf>,
    pub open_files: Vec<PathBuf>,
    pub active_file: Option<PathBuf>,
    pub validation_limit_mb: usize,
    pub request_timeout_seconds: u64,
    /// Extra include roots used when compiling `.proto` documents.
    #[serde(default)]
    pub proto_include_paths: Vec<PathBuf>,
    #[serde(default = "default_true")]
    pub follow_redirects: bool,
    #[serde(default)]
    pub allow_insecure_localhost_tls: bool,
    #[serde(default = "default_environments")]
    pub environments: Vec<EnvironmentProfile>,
    #[serde(default = "default_active_environment")]
    pub active_environment: String,
    pub preview_width: f32,
    pub problems_panel_height: f32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            dark_theme: false,
            theme_preset: String::new(),
            editor_theme_preset: String::new(),
            vim_mode: false,
            vim_owns_ctrl_keys: true,
            vim_timeout_ms: VIM_TIMEOUT.as_millis() as u64,
            show_line_numbers: true,
            word_wrap: true,
            indent_size: 2,
            editor_font_size: 14,
            editor_line_spacing_percent: 150,
            ui_font_family: String::new(),
            editor_font_family: String::new(),
            ui_language: "en".to_string(),
            window_controls_position: TabCloseButtonPosition::Auto,
            tab_close_button_position: TabCloseButtonPosition::Auto,
            show_preview: true,
            follow_cursor: false,
            compact_rows: false,
            recent_files: Vec::new(),
            open_files: Vec::new(),
            active_file: None,
            validation_limit_mb: 10,
            request_timeout_seconds: 10,
            proto_include_paths: Vec::new(),
            follow_redirects: true,
            allow_insecure_localhost_tls: false,
            environments: default_environments(),
            active_environment: default_active_environment(),
            preview_width: 500.,
            problems_panel_height: 190.,
        }
    }
}

pub(crate) fn load_settings() -> AppSettings {
    let Some(path) = settings_path() else {
        return AppSettings::default();
    };
    let settings: AppSettings = fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    normalize_settings(settings)
}

pub(super) fn normalize_settings(mut settings: AppSettings) -> AppSettings {
    settings.theme_preset = match ThemePreset::from_id(&settings.theme_preset) {
        Some(preset) => {
            settings.dark_theme = preset.is_dark();
            preset.id().to_string()
        }
        None => {
            let preset = if settings.dark_theme {
                ThemePreset::VscodeDark
            } else {
                ThemePreset::VscodeLight
            };
            preset.id().to_string()
        }
    };
    settings.editor_theme_preset = match ThemePreset::from_id(&settings.editor_theme_preset) {
        Some(preset) => preset.id().to_string(),
        None => String::new(),
    };
    settings.validation_limit_mb = settings.validation_limit_mb.clamp(1, 100);
    settings.request_timeout_seconds = settings.request_timeout_seconds.clamp(1, 300);
    settings.vim_timeout_ms = settings.vim_timeout_ms.clamp(100, 5000);
    settings.editor_font_size = settings.editor_font_size.clamp(EDITOR_FONT_SIZE_MIN, EDITOR_FONT_SIZE_MAX);
    settings.editor_line_spacing_percent = settings
        .editor_line_spacing_percent
        .clamp(EDITOR_LINE_SPACING_MIN, EDITOR_LINE_SPACING_MAX);
    settings.indent_size = if settings.indent_size >= 4 { 4 } else { 2 };
    settings.problems_panel_height = settings.problems_panel_height.clamp(110., 480.);
    if settings.environments.is_empty() {
        settings.environments = default_environments();
    }
    if !settings
        .environments
        .iter()
        .any(|env| env.name == settings.active_environment)
    {
        settings.active_environment = settings.environments[0].name.clone();
    }
    if !crate::i18n::languages()
        .iter()
        .any(|language| language.code == settings.ui_language)
        && !(cfg!(debug_assertions) && settings.ui_language == "pseudo")
    {
        settings.ui_language = "en".to_string();
    }
    settings
}

pub(super) fn bounded_setting_value(input: &str, current: u8, minimum: u8, maximum: u8) -> Option<u8> {
    if input.trim().is_empty() {
        Some(current)
    } else {
        input
            .trim()
            .parse::<usize>()
            .ok()
            .map(|value| value.clamp(minimum as usize, maximum as usize) as u8)
    }
}

/// Steps the editor font size to the next fixed preset (`12`, `14`, `16`, `18`).
/// Values already at or beyond the boundary in the requested direction are kept unchanged.
pub(super) fn step_editor_font_size(current: u8, zoom_in: bool) -> u8 {
    if zoom_in {
        EDITOR_FONT_SIZE_PRESETS
            .into_iter()
            .find(|&preset| preset > current)
            .unwrap_or(current)
    } else {
        EDITOR_FONT_SIZE_PRESETS
            .into_iter()
            .rev()
            .find(|&preset| preset < current)
            .unwrap_or(current)
    }
}

/// Pixel-scroll threshold before a high-resolution wheel/trackpad gesture
/// triggers a single font-size step.
const EDITOR_ZOOM_PIXEL_THRESHOLD: f32 = 24.0;

/// Converts a scroll-wheel delta into a discrete zoom step (`+1` = zoom in,
/// `-1` = zoom out, `0` = no step yet), accumulating sub-threshold pixel deltas.
pub(super) fn accumulate_zoom_scroll_delta(
    accum: &mut f32,
    delta: ScrollDelta,
    touch_phase: TouchPhase,
) -> i8 {
    if matches!(touch_phase, TouchPhase::Ended) {
        *accum = 0.0;
        return 0;
    }
    match delta {
        ScrollDelta::Lines(lines) => {
            *accum = 0.0;
            if lines.y > 0.0 {
                1
            } else if lines.y < 0.0 {
                -1
            } else {
                0
            }
        }
        ScrollDelta::Pixels(pixels) => {
            let dy = pixels.y.as_f32();
            if dy == 0.0 {
                return 0;
            }
            if (*accum > 0.0 && dy < 0.0) || (*accum < 0.0 && dy > 0.0) {
                *accum = 0.0;
            }
            *accum += dy;
            if *accum >= EDITOR_ZOOM_PIXEL_THRESHOLD {
                *accum = 0.0;
                1
            } else if *accum <= -EDITOR_ZOOM_PIXEL_THRESHOLD {
                *accum = 0.0;
                -1
            } else {
                0
            }
        }
    }
}

pub(super) fn settings_path() -> Option<PathBuf> {
    ProjectDirs::from("com", "Apiary", "Apiary")
        .map(|dirs| dirs.config_dir().join("settings.json"))
}

pub(super) fn save_settings(settings: &AppSettings) {
    let Some(path) = settings_path() else {
        return;
    };
    let Some(parent) = path.parent() else {
        return;
    };
    if let Err(error) = fs::create_dir_all(parent)
        .and_then(|()| serde_json::to_vec_pretty(settings).map_err(std::io::Error::other))
        .and_then(|bytes| atomic_write(&path, &bytes))
    {
        eprintln!("Could not save workspace settings: {error}");
    }
}

impl Workspace {
        /// Persist the Vim ambiguous-mapping timeout from its input.
        pub(super) fn apply_proto_include_paths(
            &mut self,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let value = self.proto_include_input.read(cx).value().to_string();
            let paths = value
                .split(',')
                .map(str::trim)
                .filter(|path| !path.is_empty())
                .map(PathBuf::from)
                .collect::<Vec<_>>();
            if paths == self.settings.proto_include_paths {
                return;
            }
            self.settings.proto_include_paths = paths.clone();
            save_settings(&self.settings);
            let display = paths
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join(", ");
            self.proto_include_input.update(cx, |state, cx| {
                state.set_value(display.clone(), window, cx);
            });
            let document_ids = self
                .documents
                .iter()
                .filter(|document| document.language == "proto" && !document.reflected)
                .map(|document| document.id)
                .collect::<Vec<_>>();
            for document_id in document_ids {
                self.schedule_validation(document_id, false, cx);
            }
            let message = if paths.is_empty() {
                ui_text(&self.settings.ui_language, "Proto include paths cleared")
            } else {
                ui_text_with(
                    &self.settings.ui_language,
                    "Proto include paths saved · {paths}",
                    &[("{paths}", &display)],
                )
            };
            self.settings_feedback = Some(SettingsFeedback::success(message.clone()));
            self.status = message;
            cx.notify();
        }

        pub(super) fn apply_vim_timeout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
            let raw = self.vim_timeout_input.read(cx).value().trim().to_string();
            let value = if raw.is_empty() {
                self.settings.vim_timeout_ms
            } else {
                match raw.parse::<u64>() {
                    Ok(value) if (100..=5000).contains(&value) => value,
                    _ => {
                        let message = ui_text(
                            &self.settings.ui_language,
                            "Mapping timeout must be a whole number from 100 to 5000 ms.",
                        );
                        self.settings_feedback =
                            Some(SettingsFeedback::error(message.clone()));
                        self.status = message;
                        cx.notify();
                        cx.refresh_windows();
                        return;
                    }
                }
            };
            self.vim_timeout_input.update(cx, |state, cx| {
                state.set_value(String::new(), window, cx);
                state.set_placeholder(format!("{value} ms"), window, cx);
            });
            if value == self.settings.vim_timeout_ms {
                return;
            }
            self.settings.vim_timeout_ms = value;
            save_settings(&self.settings);
            let message = ui_text_with(
                &self.settings.ui_language,
                "Mapping timeout saved · {ms} ms",
                &[("{ms}", &value.to_string())],
            );
            self.settings_feedback = Some(SettingsFeedback::success(message.clone()));
            self.status = message;
            cx.notify();
            cx.refresh_windows();
        }

        pub(super) fn apply_limits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
            let validation_limit = self.validation_limit_input.read(cx).value().trim().to_string();
            let timeout = self.timeout_input.read(cx).value().trim().to_string();
            let validation_limit = if validation_limit.is_empty() {
                self.settings.validation_limit_mb
            } else if let Ok(value) = validation_limit.parse::<usize>() {
                if (1..=100).contains(&value) {
                    value
                } else {
                    let message = ui_text(
                        &self.settings.ui_language,
                        "Validation limit must be a whole number from 1 to 100 MiB.",
                    );
                    self.settings_feedback = Some(SettingsFeedback::error(message.clone()));
                    self.status = message;
                    cx.notify();
                    cx.refresh_windows();
                    return;
                }
            } else {
                let message = ui_text(
                    &self.settings.ui_language,
                    "Validation limit must be a whole number from 1 to 100 MiB.",
                );
                self.settings_feedback = Some(SettingsFeedback::error(message.clone()));
                self.status = message;
                cx.notify();
                cx.refresh_windows();
                return;
            };
            let timeout = if timeout.is_empty() {
                self.settings.request_timeout_seconds
            } else if let Ok(value) = timeout.parse::<u64>() {
                if (1..=300).contains(&value) {
                    value
                } else {
                    let message = ui_text(
                        &self.settings.ui_language,
                        "Request timeout must be a whole number from 1 to 300 seconds.",
                    );
                    self.settings_feedback = Some(SettingsFeedback::error(message.clone()));
                    self.status = message;
                    cx.notify();
                    cx.refresh_windows();
                    return;
                }
            } else {
                let message = ui_text(
                    &self.settings.ui_language,
                    "Request timeout must be a whole number from 1 to 300 seconds.",
                );
                self.settings_feedback = Some(SettingsFeedback::error(message.clone()));
                self.status = message;
                cx.notify();
                cx.refresh_windows();
                return;
            };
            let seconds_suffix = ui_text(&self.settings.ui_language, "seconds");
            self.validation_limit_input.update(cx, |state, cx| {
                state.set_value(String::new(), window, cx);
                state.set_placeholder(format!("{validation_limit} MiB"), window, cx);
            });
            self.timeout_input.update(cx, |state, cx| {
                state.set_value(String::new(), window, cx);
                state.set_placeholder(format!("{timeout} {seconds_suffix}"), window, cx);
            });
            if validation_limit == self.settings.validation_limit_mb
                && timeout == self.settings.request_timeout_seconds
            {
                return;
            }
            self.settings.validation_limit_mb = validation_limit;
            self.settings.request_timeout_seconds = timeout;
            save_settings(&self.settings);
            match build_http_client(&self.settings, false) {
                Ok(client) => {
                    self.http_client = client;
                    if let Ok(insecure) = build_http_client(&self.settings, true) {
                        self.localhost_insecure_client = insecure;
                    }
                    if let Ok(streaming) = build_streaming_http_client(&self.settings, false) {
                        self.streaming_http_client = streaming;
                    }
                    if let Ok(insecure_streaming) = build_streaming_http_client(&self.settings, true)
                    {
                        self.localhost_insecure_streaming_client = insecure_streaming;
                    }
                    let message = ui_text_with(
                        &self.settings.ui_language,
                        "Limits saved · validation {limit} MiB · timeout {timeout}s",
                        &[
                            ("{limit}", &validation_limit.to_string()),
                            ("{timeout}", &timeout.to_string()),
                        ],
                    );
                    self.settings_feedback = Some(SettingsFeedback::success(message.clone()));
                    self.status = message;
                    if let Some(document_id) = self.active().map(|document| document.id) {
                        self.schedule_validation(document_id, false, cx);
                    }
                }
                Err(error) => {
                    let message = ui_text_with(
                        &self.settings.ui_language,
                        "Could not update HTTP client: {error}",
                        &[("{error}", &error.to_string())],
                    );
                    self.settings_feedback = Some(SettingsFeedback::error(message.clone()));
                    self.status = message;
                }
            }
            cx.notify();
            cx.refresh_windows();
        }

        /// Applies the font-family fields and re-paints the theme with the
        /// overrides on top of the active preset.
        pub(super) fn apply_font_families(
            &mut self,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let ui_raw = self
                .ui_font_family_input
                .read(cx)
                .value()
                .trim()
                .to_string();
            let editor_raw = self
                .editor_font_family_input
                .read(cx)
                .value()
                .trim()
                .to_string();
            if ui_raw.is_empty() && editor_raw.is_empty() {
                return;
            }
            let changed = (!ui_raw.is_empty() && ui_raw != self.settings.ui_font_family)
                || (!editor_raw.is_empty() && editor_raw != self.settings.editor_font_family);
            if !ui_raw.is_empty() {
                self.settings.ui_font_family = ui_raw;
            }
            if !editor_raw.is_empty() {
                self.settings.editor_font_family = editor_raw;
            }
            self.ui_font_family_input.update(cx, |state, cx| {
                state.set_value(String::new(), window, cx);
            });
            self.editor_font_family_input.update(cx, |state, cx| {
                state.set_value(String::new(), window, cx);
            });
            self.sync_settings_input_placeholders(window, cx);
            if !changed {
                return;
            }
            self.reapply_font_families(cx);
            save_settings(&self.settings);
            let message = ui_text(&self.settings.ui_language, "Font settings saved");
            self.settings_feedback = Some(SettingsFeedback::success(message.clone()));
            self.status = message;
            cx.notify();
        }

        /// Clears one font override and falls back to the theme's font.
        pub(super) fn reset_font_family(
            &mut self,
            ui_font: bool,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            if ui_font {
                self.settings.ui_font_family.clear();
            } else {
                self.settings.editor_font_family.clear();
            }
            self.reapply_font_families(cx);
            self.sync_settings_input_placeholders(window, cx);
            save_settings(&self.settings);
            cx.notify();
        }

        fn reapply_font_families(&mut self, cx: &mut Context<Self>) {
            if let Some(preset) = ThemePreset::from_id(&self.settings.theme_preset) {
                apply_theme_preset(cx, preset);
            }
            crate::theme::apply_font_overrides(
                cx,
                &self.settings.ui_font_family,
                &self.settings.editor_font_family,
            );
            cx.refresh_windows();
        }

        pub(super) fn apply_editor_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
            let in_range = |raw: &str, minimum: usize, maximum: usize| {
                raw.trim().is_empty()
                    || raw
                        .trim()
                        .parse::<usize>()
                        .is_ok_and(|value| (minimum..=maximum).contains(&value))
            };
            let font_raw = self.editor_font_size_input.read(cx).value().to_string();
            let spacing_raw = self.editor_line_spacing_input.read(cx).value().to_string();
            if !in_range(&font_raw, EDITOR_FONT_SIZE_MIN as usize, EDITOR_FONT_SIZE_MAX as usize)
                || !in_range(
                    &spacing_raw,
                    EDITOR_LINE_SPACING_MIN as usize,
                    EDITOR_LINE_SPACING_MAX as usize,
                )
            {
                let message = ui_text(
                    &self.settings.ui_language,
                    "Font size and line spacing must be whole numbers.",
                );
                self.settings_feedback = Some(SettingsFeedback::error(message.clone()));
                self.status = message;
                cx.notify();
                cx.refresh_windows();
                return;
            }
            let font_size = bounded_setting_value(
                &self.editor_font_size_input.read(cx).value(),
                self.settings.editor_font_size,
                EDITOR_FONT_SIZE_MIN,
                EDITOR_FONT_SIZE_MAX,
            );
            let line_spacing = bounded_setting_value(
                &self.editor_line_spacing_input.read(cx).value(),
                self.settings.editor_line_spacing_percent,
                EDITOR_LINE_SPACING_MIN,
                EDITOR_LINE_SPACING_MAX,
            );
            let (Some(font_size), Some(line_spacing)) = (font_size, line_spacing) else {
                let message = ui_text(
                    &self.settings.ui_language,
                    "Font size and line spacing must be whole numbers.",
                );
                self.settings_feedback = Some(SettingsFeedback::error(message.clone()));
                self.status = message;
                cx.notify();
                cx.refresh_windows();
                return;
            };

            self.editor_font_size_input.update(cx, |state, cx| {
                state.set_value(String::new(), window, cx);
                state.set_placeholder(format!("{font_size} px"), window, cx);
            });
            self.editor_line_spacing_input.update(cx, |state, cx| {
                state.set_value(String::new(), window, cx);
                state.set_placeholder(format!("{line_spacing}%"), window, cx);
            });
            if font_size == self.settings.editor_font_size
                && line_spacing == self.settings.editor_line_spacing_percent
            {
                return;
            }
            self.settings.editor_font_size = font_size;
            self.settings.editor_line_spacing_percent = line_spacing;
            save_settings(&self.settings);
            let message = ui_text_with(
                &self.settings.ui_language,
                "Editor typography saved · {size}px · {spacing}%",
                &[
                    ("{size}", &font_size.to_string()),
                    ("{spacing}", &line_spacing.to_string()),
                ],
            );
            self.settings_feedback = Some(SettingsFeedback::success(message.clone()));
            self.status = message;
            cx.notify();
            cx.refresh_windows();
        }

        pub(super) fn on_toggle_vim_mode(&mut self, _: &mut Window, cx: &mut Context<Self>) {
            self.settings.vim_mode = !self.settings.vim_mode;
            self.cancel_vim_timeout();
            for document in &mut self.documents {
                // Keep the engine alive across the toggle: registers, marks
                // and the pending command survive. Only the host cursor is
                // re-seeded, and a half-typed mapping is discarded.
                document.vim_engine.drop_pending_prefix();
                if self.settings.vim_mode {
                    // Toggling on is also the cheap way to pick up edits to
                    // ~/.vimcorerc without a restart.
                    document.vim_engine.reload_config();
                }
                let text = document.editor.read(cx).value().to_string();
                let position = document.editor.read(cx).cursor_position();
                let cursor_offset = vim_engine::position_to_byte_offset(&text, position);
                document.vim_engine.sync_cursor(&text, cursor_offset);
                document.vim_undo.clear();
                document.vim_block_insert = None;
                if !self.settings.vim_mode {
                    document.vim_search_matches.clear();
                    document.vim_search_current = None;
                }
            }
            self.vim_message = None;
            save_settings(&self.settings);
            self.status = if self.settings.vim_mode {
                if self.settings.ui_language == "es" {
                    "Modo Vim activado".to_string()
                } else {
                    "Vim mode enabled".to_string()
                }
            } else {
                ui_text(&self.settings.ui_language, "Vim mode disabled")
            };
            cx.notify();
            cx.refresh_windows();
        }

        /// Whether Vim or the editor owns Ctrl chords in insert mode.
        pub(super) fn on_toggle_vim_ctrl_keys(&mut self, cx: &mut Context<Self>) {
            self.settings.vim_owns_ctrl_keys = !self.settings.vim_owns_ctrl_keys;
            save_settings(&self.settings);
            self.status = ui_text(
                &self.settings.ui_language,
                if self.settings.vim_owns_ctrl_keys {
                    "Vim owns Ctrl keys in insert mode"
                } else {
                    "Editor keeps Ctrl keys in insert mode"
                },
            );
            cx.notify();
        }

        pub(super) fn on_toggle_line_numbers(&mut self, window: &mut Window, cx: &mut Context<Self>) {            self.settings.show_line_numbers = !self.settings.show_line_numbers;
            let show_line_numbers = self.settings.show_line_numbers;
            self.body_input.update(cx, |state, cx| {
                state.set_line_number(show_line_numbers, window, cx);
            });
            self.settings_preview_editor.update(cx, |state, cx| {
                state.set_line_number(show_line_numbers, window, cx);
            });
            for document in &mut self.documents {
                document
                    .vim_engine
                    .set_number(show_line_numbers);
                document.editor.update(cx, |state, cx| {
                    state.set_line_number(show_line_numbers, window, cx);
                });
            }
            for tab in &self.request_tabs {
                tab.body_input.update(cx, |state, cx| {
                    state.set_line_number(show_line_numbers, window, cx);
                });
                tab.response_input.update(cx, |state, cx| {
                    state.set_line_number(show_line_numbers, window, cx);
                });
            }
            save_settings(&self.settings);
            self.status = ui_text(
                &self.settings.ui_language,
                if show_line_numbers {
                    "Line numbers shown"
                } else {
                    "Line numbers hidden"
                },
            );
            cx.notify();
            cx.refresh_windows();
        }

        pub(super) fn on_set_ui_language(
            &mut self,
            language: &str,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            self.settings.ui_language = language.to_string();
            save_settings(&self.settings);
            self.operation_filter.update(cx, |state, cx| {
                state.set_placeholder(ui_text(language, "Search endpoints"), window, cx);
            });
            self.schema_filter.update(cx, |state, cx| {
                state.set_placeholder(ui_text(language, "Search schemas"), window, cx);
            });
            self.endpoint_list_filter.update(cx, |state, cx| {
                state.set_placeholder(ui_text(language, "Filter endpoints…"), window, cx);
            });
            self.settings_search_input.update(cx, |state, cx| {
                state.set_placeholder(ui_text(language, "Search settings…"), window, cx);
            });
            self.settings_theme_filter.update(cx, |state, cx| {
                state.set_placeholder(ui_text(language, "Filter themes…"), window, cx);
            });
            self.problems_filter.update(cx, |state, cx| {
                state.set_placeholder(ui_text(language, "Filter problems…"), window, cx);
            });
            self.quick_jump_input.update(cx, |state, cx| {
                state.set_placeholder(
                    ui_text(language, "Jump to endpoint, schema, tab, or command…"),
                    window,
                    cx,
                );
            });
            let seconds_suffix = ui_text(language, "seconds");
            let timeout = self.settings.request_timeout_seconds;
            self.timeout_input.update(cx, |state, cx| {
                state.set_placeholder(format!("{timeout} {seconds_suffix}"), window, cx);
            });
            let native_name = if language == "pseudo" {
                "⟦Pseudo⟧".to_string()
            } else {
                crate::i18n::language(language).native_name.to_string()
            };
            self.status = ui_text_with(
                &language,
                "Interface language: {language}",
                &[("{language}", &native_name)],
            );
            cx.notify();
            cx.refresh_windows();
        }

        /// Highlight theme used by every code editor: the separate editor
        /// theme when one is set, otherwise the interface theme.
        pub(super) fn editor_highlight_theme(
            &self,
            cx: &App,
        ) -> std::sync::Arc<gpui_kit::component::highlighter::HighlightTheme> {
            ThemePreset::from_id(&self.settings.editor_theme_preset)
                .and_then(|preset| preset.highlight_theme())
                .unwrap_or_else(|| cx.theme().highlight_theme.clone())
        }

        pub(super) fn on_select_editor_theme(
            &mut self,
            preset: Option<ThemePreset>,
            cx: &mut Context<Self>,
        ) {
            self.settings.editor_theme_preset =
                preset.map(|preset| preset.id().to_string()).unwrap_or_default();
            save_settings(&self.settings);
            self.status = match preset {
                Some(preset) => ui_text_with(
                    &self.settings.ui_language,
                    "Editor theme: {theme}",
                    &[("{theme}", preset.label())],
                ),
                None => ui_text(
                    &self.settings.ui_language,
                    "Editor theme follows the interface theme",
                ),
            };
            cx.notify();
            cx.refresh_windows();
        }

        /// Refresh numeric setting input placeholders to reflect current values.
        pub(super) fn sync_settings_input_placeholders(
            &mut self,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let seconds_suffix = ui_text(&self.settings.ui_language, "seconds");
            let font_ph = format!("{} px", self.settings.editor_font_size);
            let spacing_ph = format!("{}%", self.settings.editor_line_spacing_percent);
            let limit_ph = format!("{} MiB", self.settings.validation_limit_mb);
            let timeout_ph = format!("{} {seconds_suffix}", self.settings.request_timeout_seconds);
            let vim_ph = format!("{} ms", self.settings.vim_timeout_ms);
            self.editor_font_size_input.update(cx, |s, cx| {
                s.set_value(String::new(), window, cx);
                s.set_placeholder(font_ph, window, cx);
            });
            self.editor_line_spacing_input.update(cx, |s, cx| {
                s.set_value(String::new(), window, cx);
                s.set_placeholder(spacing_ph, window, cx);
            });
            self.validation_limit_input.update(cx, |s, cx| {
                s.set_value(String::new(), window, cx);
                s.set_placeholder(limit_ph, window, cx);
            });
            self.timeout_input.update(cx, |s, cx| {
                s.set_value(String::new(), window, cx);
                s.set_placeholder(timeout_ph, window, cx);
            });
            self.vim_timeout_input.update(cx, |s, cx| {
                s.set_value(String::new(), window, cx);
                s.set_placeholder(vim_ph, window, cx);
            });
            let ui_font_ph = if self.settings.ui_font_family.trim().is_empty() {
                ui_text(&self.settings.ui_language, "Theme default")
            } else {
                self.settings.ui_font_family.clone()
            };
            let editor_font_ph = if self.settings.editor_font_family.trim().is_empty() {
                ui_text(&self.settings.ui_language, "Theme default")
            } else {
                self.settings.editor_font_family.clone()
            };
            self.ui_font_family_input.update(cx, |s, cx| {
                s.set_value(String::new(), window, cx);
                s.set_placeholder(ui_font_ph, window, cx);
            });
            self.editor_font_family_input.update(cx, |s, cx| {
                s.set_value(String::new(), window, cx);
                s.set_placeholder(editor_font_ph, window, cx);
            });
        }

        pub(super) fn set_editor_font_size(
            &mut self,
            size: u8,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            self.apply_editor_font_size(size, true, window, cx);
        }

        pub(super) fn apply_editor_font_size(
            &mut self,
            size: u8,
            show_settings_feedback: bool,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let clamped = size.clamp(EDITOR_FONT_SIZE_MIN, EDITOR_FONT_SIZE_MAX);
            if clamped == self.settings.editor_font_size {
                return;
            }
            self.settings.editor_font_size = clamped;
            save_settings(&self.settings);
            self.editor_font_size_input.update(cx, |s, cx| {
                s.set_value(String::new(), window, cx);
                s.set_placeholder(format!("{clamped} px"), window, cx);
            });
            let message = ui_text_with(
                &self.settings.ui_language,
                "Editor typography saved · {size}px · {spacing}%",
                &[
                    ("{size}", &clamped.to_string()),
                    ("{spacing}", &self.settings.editor_line_spacing_percent.to_string()),
                ],
            );
            if show_settings_feedback {
                self.settings_feedback = Some(SettingsFeedback::success(message.clone()));
            }
            self.status = message;
            cx.notify();
            cx.refresh_windows();
        }

        pub(super) fn set_editor_line_spacing(
            &mut self,
            percent: u8,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let clamped = percent.clamp(EDITOR_LINE_SPACING_MIN, EDITOR_LINE_SPACING_MAX);
            if clamped == self.settings.editor_line_spacing_percent {
                return;
            }
            self.settings.editor_line_spacing_percent = clamped;
            save_settings(&self.settings);
            self.editor_line_spacing_input.update(cx, |s, cx| {
                s.set_value(String::new(), window, cx);
                s.set_placeholder(format!("{clamped}%"), window, cx);
            });
            let message = ui_text_with(
                &self.settings.ui_language,
                "Editor typography saved · {size}px · {spacing}%",
                &[
                    ("{size}", &self.settings.editor_font_size.to_string()),
                    ("{spacing}", &clamped.to_string()),
                ],
            );
            self.settings_feedback = Some(SettingsFeedback::success(message.clone()));
            self.status = message;
            cx.notify();
            cx.refresh_windows();
        }

        pub(super) fn set_validation_limit(
            &mut self,
            limit_mb: usize,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let clamped = limit_mb.clamp(1, 100);
            if clamped == self.settings.validation_limit_mb {
                return;
            }
            self.settings.validation_limit_mb = clamped;
            save_settings(&self.settings);
            self.validation_limit_input.update(cx, |s, cx| {
                s.set_value(String::new(), window, cx);
                s.set_placeholder(format!("{clamped} MiB"), window, cx);
            });
            let message = ui_text_with(
                &self.settings.ui_language,
                "Limits saved · validation {limit} MiB · timeout {timeout}s",
                &[
                    ("{limit}", &clamped.to_string()),
                    ("{timeout}", &self.settings.request_timeout_seconds.to_string()),
                ],
            );
            self.settings_feedback = Some(SettingsFeedback::success(message.clone()));
            self.status = message;
            if let Some(document_id) = self.active().map(|document| document.id) {
                self.schedule_validation(document_id, false, cx);
            }
            cx.notify();
            cx.refresh_windows();
        }

        pub(super) fn set_request_timeout(
            &mut self,
            seconds: u64,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let clamped = seconds.clamp(1, 300);
            if clamped == self.settings.request_timeout_seconds {
                return;
            }
            self.settings.request_timeout_seconds = clamped;
            save_settings(&self.settings);
            let seconds_suffix = ui_text(&self.settings.ui_language, "seconds");
            self.timeout_input.update(cx, |s, cx| {
                s.set_value(String::new(), window, cx);
                s.set_placeholder(format!("{clamped} {seconds_suffix}"), window, cx);
            });
            match build_http_client(&self.settings, false) {
                Ok(client) => {
                    self.http_client = client;
                    if let Ok(insecure) = build_http_client(&self.settings, true) {
                        self.localhost_insecure_client = insecure;
                    }
                    if let Ok(streaming) = build_streaming_http_client(&self.settings, false) {
                        self.streaming_http_client = streaming;
                    }
                    if let Ok(insecure_streaming) = build_streaming_http_client(&self.settings, true)
                    {
                        self.localhost_insecure_streaming_client = insecure_streaming;
                    }
                    let message = ui_text_with(
                        &self.settings.ui_language,
                        "Limits saved · validation {limit} MiB · timeout {timeout}s",
                        &[
                            ("{limit}", &self.settings.validation_limit_mb.to_string()),
                            ("{timeout}", &clamped.to_string()),
                        ],
                    );
                    self.settings_feedback = Some(SettingsFeedback::success(message.clone()));
                    self.status = message;
                }
                Err(error) => {
                    let message = ui_text_with(
                        &self.settings.ui_language,
                        "Could not update HTTP client: {error}",
                        &[("{error}", &error.to_string())],
                    );
                    self.settings_feedback = Some(SettingsFeedback::error(message.clone()));
                    self.status = message;
                }
            }
            cx.notify();
            cx.refresh_windows();
        }

        pub(super) fn set_vim_timeout(
            &mut self,
            ms: u64,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let clamped = ms.clamp(100, 5000);
            if clamped == self.settings.vim_timeout_ms {
                return;
            }
            self.settings.vim_timeout_ms = clamped;
            save_settings(&self.settings);
            self.vim_timeout_input.update(cx, |s, cx| {
                s.set_value(String::new(), window, cx);
                s.set_placeholder(format!("{clamped} ms"), window, cx);
            });
            let message = ui_text_with(
                &self.settings.ui_language,
                "Mapping timeout saved · {ms} ms",
                &[("{ms}", &clamped.to_string())],
            );
            self.settings_feedback = Some(SettingsFeedback::success(message.clone()));
            self.status = message;
            cx.notify();
            cx.refresh_windows();
        }

        pub(super) fn on_set_window_controls_position(
            &mut self,
            position: TabCloseButtonPosition,
            cx: &mut Context<Self>,
        ) {
            if self.settings.window_controls_position == position {
                return;
            }
            self.settings.window_controls_position = position;
            save_settings(&self.settings);
            let label = match position {
                TabCloseButtonPosition::Auto => ui_text(&self.settings.ui_language, "System"),
                TabCloseButtonPosition::Left => ui_text(&self.settings.ui_language, "Left"),
                TabCloseButtonPosition::Right => ui_text(&self.settings.ui_language, "Right"),
            };
            self.status = ui_text_with(
                &self.settings.ui_language,
                "Window controls · {position}",
                &[("{position}", &label)],
            );
            cx.notify();
        }

        pub(super) fn on_set_tab_close_button_position(
            &mut self,
            position: TabCloseButtonPosition,
            cx: &mut Context<Self>,
        ) {
            if self.settings.tab_close_button_position == position {
                return;
            }
            self.settings.tab_close_button_position = position;
            save_settings(&self.settings);
            let label = match position {
                TabCloseButtonPosition::Auto => ui_text(&self.settings.ui_language, "System"),
                TabCloseButtonPosition::Left => ui_text(&self.settings.ui_language, "Left"),
                TabCloseButtonPosition::Right => ui_text(&self.settings.ui_language, "Right"),
            };
            self.status = ui_text_with(
                &self.settings.ui_language,
                "Tab close button · {position}",
                &[("{position}", &label)],
            );
            cx.notify();
        }

        pub(super) fn on_toggle_follow_cursor(&mut self, cx: &mut Context<Self>) {
            self.follow_cursor = !self.follow_cursor;
            self.settings.follow_cursor = self.follow_cursor;
            self.last_followed_line = None;
            save_settings(&self.settings);
            self.status = ui_text(
                &self.settings.ui_language,
                if self.follow_cursor {
                    "Preview now follows editor cursor"
                } else {
                    "Preview no longer follows editor cursor"
                },
            );
            cx.notify();
        }

        pub(super) fn on_toggle_word_wrap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
            self.settings.word_wrap = !self.settings.word_wrap;
            let wrap = self.settings.word_wrap;
            self.body_input.update(cx, |state, cx| {
                state.set_soft_wrap(wrap, window, cx);
            });
            self.settings_preview_editor.update(cx, |state, cx| {
                state.set_soft_wrap(wrap, window, cx);
            });
            for document in &mut self.documents {
                document.editor.update(cx, |state, cx| {
                    state.set_soft_wrap(wrap, window, cx);
                });
            }
            for tab in &mut self.request_tabs {
                tab.body_input.update(cx, |state, cx| {
                    state.set_soft_wrap(wrap, window, cx);
                });
            }
            save_settings(&self.settings);
            self.status = ui_text(
                &self.settings.ui_language,
                if wrap {
                    "Word wrap enabled"
                } else {
                    "Word wrap disabled"
                },
            );
            cx.notify();
            cx.refresh_windows();
        }

        pub(super) fn on_set_indent_size(&mut self, size: u8, cx: &mut Context<Self>) {
            let normalized = if size >= 4 { 4 } else { 2 };
            if normalized == self.settings.indent_size {
                return;
            }
            self.settings.indent_size = normalized;
            let tab = TabSize {
                tab_size: normalized as usize,
                hard_tabs: false,
            };
            self.body_input.update(cx, |state, cx| state.set_tab_size(tab, cx));
            self.settings_preview_editor
                .update(cx, |state, cx| state.set_tab_size(tab, cx));
            for document in &mut self.documents {
                document.editor.update(cx, |state, cx| state.set_tab_size(tab, cx));
            }
            for tab_item in &mut self.request_tabs {
                tab_item
                    .body_input
                    .update(cx, |state, cx| state.set_tab_size(tab, cx));
            }
            save_settings(&self.settings);
            self.status = ui_text_with(
                &self.settings.ui_language,
                "Indent size set to {spaces} spaces",
                &[("{spaces}", &normalized.to_string())],
            );
            cx.notify();
            cx.refresh_windows();
        }

        pub(super) fn open_config_file(
            &mut self,
            path: PathBuf,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            if path.exists() {
                self.settings_tab_active = false;
                self.active_request_tab = None;
                self.open_path(&path, window, cx);
            } else {
                let title = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("config")
                    .to_string();
                let language = language_for_path(&path, "");
                self.settings_tab_active = false;
                self.active_request_tab = None;
                self.add_document(title, Some(path.clone()), String::new(), language, window, cx);
                self.status = ui_text_with(
                    &self.settings.ui_language,
                    "Opened {path}",
                    &[("{path}", &path.display().to_string())],
                );
                cx.notify();
            }
        }

        pub(super) fn clear_recent_files(&mut self, cx: &mut Context<Self>) {
            self.settings.recent_files.clear();
            save_settings(&self.settings);
            let message = ui_text(&self.settings.ui_language, "Recent files cleared");
            self.settings_feedback = Some(SettingsFeedback::success(message.clone()));
            self.status = message;
            cx.notify();
        }

        pub(super) fn clear_request_history(&mut self, cx: &mut Context<Self>) {
            self.request_history.clear();
            save_request_history(&self.request_history);
            let message = ui_text(&self.settings.ui_language, "Request history cleared");
            self.settings_feedback = Some(SettingsFeedback::success(message.clone()));
            self.status = message;
            cx.notify();
        }

        /// Whether any setting owned by `section` differs from its default.
        pub(super) fn section_is_modified(&self, section: SettingsSection) -> bool {
            let defaults = AppSettings::default();
            match section {
                SettingsSection::Appearance => {
                    self.settings.theme_preset != ThemePreset::VscodeLight.id()
                        && self.settings.theme_preset != ThemePreset::VscodeDark.id()
                        || !self.settings.editor_theme_preset.is_empty()
                }
                SettingsSection::Interface => {
                    self.settings.ui_language != defaults.ui_language
                        || self.settings.window_controls_position
                            != defaults.window_controls_position
                        || self.settings.tab_close_button_position
                            != defaults.tab_close_button_position
                        || self.settings.show_preview != defaults.show_preview
                        || self.settings.follow_cursor != defaults.follow_cursor
                }
                SettingsSection::Editor => {
                    self.settings.vim_mode != defaults.vim_mode
                        || self.settings.vim_owns_ctrl_keys != defaults.vim_owns_ctrl_keys
                        || self.settings.vim_timeout_ms != defaults.vim_timeout_ms
                        || self.settings.show_line_numbers != defaults.show_line_numbers
                        || self.settings.word_wrap != defaults.word_wrap
                        || self.settings.indent_size != defaults.indent_size
                        || self.settings.editor_font_size != defaults.editor_font_size
                        || self.settings.editor_line_spacing_percent
                            != defaults.editor_line_spacing_percent
                }
                SettingsSection::Requests => {
                    self.settings.validation_limit_mb != defaults.validation_limit_mb
                        || self.settings.request_timeout_seconds != defaults.request_timeout_seconds
                        || self.settings.follow_redirects != defaults.follow_redirects
                        || self.settings.allow_insecure_localhost_tls
                            != defaults.allow_insecure_localhost_tls
                }
                SettingsSection::Advanced => false,
            }
        }

        pub(super) fn confirm_restore_all_settings(
            &mut self,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let ui_language = self.settings.ui_language.clone();
            let workspace = cx.entity();
            window.open_dialog(cx, move |dialog, _, _| {
                let workspace = workspace.clone();
                let cancel_label = ui_text(&ui_language, "Cancel");
                let confirm_label = ui_text(&ui_language, "Restore all settings");
                dialog
                    .title(ui_text(&ui_language, "Restore all settings?"))
                    .w(px(420.))
                    .child(div().text_sm().child(ui_text(
                        &ui_language,
                        "This resets themes, language, editor options, and request defaults back to their original values.",
                    )))
                    .on_ok(move |_, window, cx| {
                        let _ = workspace.update(cx, |this, cx| {
                            for section in SettingsSection::all() {
                                this.restore_settings_defaults(section, window, cx);
                            }
                            let msg = ui_text(
                                &this.settings.ui_language,
                                "All settings restored to defaults",
                            );
                            this.settings_feedback =
                                Some(SettingsFeedback::success(msg.clone()));
                            this.status = msg;
                            cx.notify();
                        });
                        true
                    })
                    .footer(
                        DialogFooter::new()
                            .child(DialogClose::new().trigger(move |button| {
                                button.label(cancel_label)
                            }))
                            .child(
                                DialogAction::new().child(
                                    Button::new("confirm-restore-all-settings")
                                        .danger()
                                        .label(confirm_label),
                                ),
                            ),
                    )
            });
        }

        /// Reset the settings owned by one section to their defaults.
        pub(super) fn restore_settings_defaults(
            &mut self,
            section: SettingsSection,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let defaults = AppSettings::default();
            match section {
                SettingsSection::Appearance => {
                    self.settings.theme_preset = ThemePreset::VscodeDark.id().to_string();
                    self.settings.dark_theme = true;
                    self.settings.editor_theme_preset = defaults.editor_theme_preset.clone();
                    apply_theme_preset(cx, ThemePreset::VscodeDark);
                    crate::theme::apply_font_overrides(
                        cx,
                        &self.settings.ui_font_family,
                        &self.settings.editor_font_family,
                    );
                }
                SettingsSection::Interface => {
                    self.settings.ui_language = defaults.ui_language.clone();
                    self.settings.window_controls_position = defaults.window_controls_position;
                    self.settings.tab_close_button_position = defaults.tab_close_button_position;
                    self.settings.show_preview = defaults.show_preview;
                    self.settings.follow_cursor = defaults.follow_cursor;
                    self.follow_cursor = defaults.follow_cursor;
                    self.last_followed_line = None;
                }
                SettingsSection::Editor => {
                    self.settings.show_line_numbers = defaults.show_line_numbers;
                    self.settings.word_wrap = defaults.word_wrap;
                    self.settings.indent_size = defaults.indent_size;
                    self.settings.editor_font_size = defaults.editor_font_size;
                    self.settings.editor_line_spacing_percent =
                        defaults.editor_line_spacing_percent;
                    self.settings.ui_font_family = defaults.ui_font_family.clone();
                    self.settings.editor_font_family = defaults.editor_font_family.clone();
                    self.reapply_font_families(cx);
                    self.settings.vim_mode = defaults.vim_mode;
                    self.settings.vim_owns_ctrl_keys = defaults.vim_owns_ctrl_keys;
                    self.settings.vim_timeout_ms = defaults.vim_timeout_ms;
                    let show_line_numbers = self.settings.show_line_numbers;
                    let wrap = self.settings.word_wrap;
                    let tab = TabSize {
                        tab_size: self.settings.indent_size as usize,
                        hard_tabs: false,
                    };
                    self.body_input.update(cx, |state, cx| {
                        state.set_line_number(show_line_numbers, window, cx);
                        state.set_soft_wrap(wrap, window, cx);
                        state.set_tab_size(tab, cx);
                    });
                    self.settings_preview_editor.update(cx, |state, cx| {
                        state.set_line_number(show_line_numbers, window, cx);
                        state.set_soft_wrap(wrap, window, cx);
                        state.set_tab_size(tab, cx);
                    });
                    for document in &mut self.documents {
                        document.vim_engine.set_number(show_line_numbers);
                        document.editor.update(cx, |state, cx| {
                            state.set_line_number(show_line_numbers, window, cx);
                            state.set_soft_wrap(wrap, window, cx);
                            state.set_tab_size(tab, cx);
                        });
                    }
                    for tab_item in &mut self.request_tabs {
                        tab_item.body_input.update(cx, |state, cx| {
                            state.set_soft_wrap(wrap, window, cx);
                            state.set_tab_size(tab, cx);
                        });
                    }
                }
                SettingsSection::Requests => {
                    self.settings.validation_limit_mb = defaults.validation_limit_mb;
                    self.settings.request_timeout_seconds = defaults.request_timeout_seconds;
                    self.settings.follow_redirects = defaults.follow_redirects;
                    self.settings.allow_insecure_localhost_tls =
                        defaults.allow_insecure_localhost_tls;
                    self.rebuild_http_clients();
                }
                SettingsSection::Advanced => {}
            }
            self.sync_settings_input_placeholders(window, cx);
            save_settings(&self.settings);
            let message = ui_text(&self.settings.ui_language, "Section restored to defaults");
            self.settings_feedback = Some(SettingsFeedback::success(message.clone()));
            self.status = message;
            cx.notify();
            cx.refresh_windows();
        }

        pub(super) fn set_theme_preset(&mut self, preset: ThemePreset, cx: &mut Context<Self>) {
            self.settings.theme_preset = preset.id().to_string();
            self.settings.dark_theme = preset.is_dark();
            apply_theme_preset(cx, preset);
            crate::theme::apply_font_overrides(
                cx,
                &self.settings.ui_font_family,
                &self.settings.editor_font_family,
            );
            save_settings(&self.settings);
            cx.refresh_windows();
        }

        pub(super) fn on_toggle_theme(&mut self, _: &ToggleTheme, _: &mut Window, cx: &mut Context<Self>) {
            let current = ThemePreset::from_id(&self.settings.theme_preset).unwrap_or(
                if self.settings.dark_theme {
                    ThemePreset::VscodeDark
                } else {
                    ThemePreset::VscodeLight
                },
            );
            let next = current.opposite_default();
            self.set_theme_preset(next, cx);
            self.status = if next.is_dark() {
                "Dark theme"
            } else {
                "Light theme"
            }
            .to_string();
            cx.notify();
        }

        pub(super) fn on_toggle_compact_rows(&mut self, cx: &mut Context<Self>) {
            self.settings.compact_rows = !self.settings.compact_rows;
            save_settings(&self.settings);
            cx.notify();
        }

        pub(super) fn on_show_settings(&mut self, _: &ShowSettings, _: &mut Window, cx: &mut Context<Self>) {
            self.settings_feedback = None;
            self.settings_tab_open = true;
            self.settings_tab_active = true;
            cx.notify();
        }

        pub(super) fn rebuild_http_clients(&mut self) {
            if let Ok(client) = build_http_client(&self.settings, false) {
                self.http_client = client;
            }
            if let Ok(insecure) = build_http_client(&self.settings, true) {
                self.localhost_insecure_client = insecure;
            }
            if let Ok(streaming) = build_streaming_http_client(&self.settings, false) {
                self.streaming_http_client = streaming;
            }
            if let Ok(insecure_streaming) = build_streaming_http_client(&self.settings, true) {
                self.localhost_insecure_streaming_client = insecure_streaming;
            }
        }

        pub(super) fn http_client_for_url(&self, url: &url::Url) -> reqwest::Client {
            if self.is_insecure_localhost_url(url) {
                self.localhost_insecure_client.clone()
            } else {
                self.http_client.clone()
            }
        }

        pub(super) fn streaming_http_client_for_url(&self, url: &url::Url) -> reqwest::Client {
            if self.is_insecure_localhost_url(url) {
                self.localhost_insecure_streaming_client.clone()
            } else {
                self.streaming_http_client.clone()
            }
        }

        fn is_insecure_localhost_url(&self, url: &url::Url) -> bool {
            self.settings.allow_insecure_localhost_tls
                && url.scheme() == "https"
                && url.host_str().is_some_and(|host| {
                    let h = host.trim_end_matches('.').to_ascii_lowercase();
                    h == "localhost"
                        || h.ends_with(".localhost")
                        || h == "127.0.0.1"
                        || h == "::1"
                        || h == "[::1]"
                })
        }

        pub(super) fn set_follow_redirects(&mut self, enabled: bool, cx: &mut Context<Self>) {
            self.settings.follow_redirects = enabled;
            save_settings(&self.settings);
            self.rebuild_http_clients();
            let message = ui_text(
                &self.settings.ui_language,
                if enabled {
                    "HTTP redirects enabled"
                } else {
                    "HTTP redirects disabled"
                },
            );
            self.settings_feedback = Some(SettingsFeedback::success(message.clone()));
            self.status = message;
            cx.notify();
        }

        pub(super) fn set_allow_insecure_localhost_tls(
            &mut self,
            enabled: bool,
            cx: &mut Context<Self>,
        ) {
            self.settings.allow_insecure_localhost_tls = enabled;
            save_settings(&self.settings);
            self.rebuild_http_clients();
            let message = ui_text(
                &self.settings.ui_language,
                if enabled {
                    "Self-signed TLS certificates allowed on localhost"
                } else {
                    "Strict TLS verification enabled for localhost"
                },
            );
            self.settings_feedback = Some(SettingsFeedback::success(message.clone()));
            self.status = message;
            cx.notify();
        }

        pub(super) fn active_env_variables(&self) -> Vec<(String, String)> {
            self.settings
                .environments
                .iter()
                .find(|env| env.name == self.settings.active_environment)
                .map(|env| env.variables.clone())
                .unwrap_or_default()
        }

        pub(super) fn set_active_environment(&mut self, name: String, cx: &mut Context<Self>) {
            if self.settings.environments.iter().any(|env| env.name == name) {
                self.settings.active_environment = name.clone();
                save_settings(&self.settings);
                self.status = ui_text_with(
                    &self.settings.ui_language,
                    "Active environment: {name}",
                    &[("{name}", &name)],
                );
                cx.notify();
            }
        }

        pub(super) fn create_environment(
            &mut self,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let name = self.new_env_name_input.read(cx).value().trim().to_string();
            if name.is_empty() {
                return;
            }
            if !self
                .settings
                .environments
                .iter()
                .any(|env| env.name.eq_ignore_ascii_case(&name))
            {
                self.settings.environments.push(EnvironmentProfile {
                    name: name.clone(),
                    variables: Vec::new(),
                });
            }
            self.settings.active_environment = name.clone();
            save_settings(&self.settings);
            self.new_env_name_input
                .update(cx, |state, cx| state.set_value(String::new(), window, cx));
            self.status = ui_text_with(
                &self.settings.ui_language,
                "Active environment: {name}",
                &[("{name}", &name)],
            );
            cx.notify();
        }

        pub(super) fn delete_environment(&mut self, name: &str, cx: &mut Context<Self>) {
            if self.settings.environments.len() <= 1 {
                return;
            }
            self.settings.environments.retain(|env| env.name != name);
            if self.settings.active_environment == name
                && let Some(first) = self.settings.environments.first()
            {
                self.settings.active_environment = first.name.clone();
            }
            save_settings(&self.settings);
            self.status = ui_text_with(
                &self.settings.ui_language,
                "Removed environment {name}",
                &[("{name}", name)],
            );
            cx.notify();
        }

        pub(super) fn add_env_variable(
            &mut self,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let key = self.env_var_name_input.read(cx).value().trim().to_string();
            let value = self.env_var_value_input.read(cx).value().to_string();
            if key.is_empty() {
                return;
            }
            if let Some(env) = self
                .settings
                .environments
                .iter_mut()
                .find(|env| env.name == self.settings.active_environment)
            {
                if let Some((_, existing)) = env.variables.iter_mut().find(|(k, _)| k == &key) {
                    *existing = value;
                } else {
                    env.variables.push((key.clone(), value));
                }
            }
            save_settings(&self.settings);
            self.env_var_name_input
                .update(cx, |state, cx| state.set_value(String::new(), window, cx));
            self.env_var_value_input
                .update(cx, |state, cx| state.set_value(String::new(), window, cx));
            self.status = ui_text_with(
                &self.settings.ui_language,
                "Saved variable {key} in {env}",
                &[
                    ("{key}", &format!("{{{{{key}}}}}")),
                    ("{env}", &self.settings.active_environment),
                ],
            );
            cx.notify();
        }

        pub(super) fn remove_env_variable(&mut self, key: &str, cx: &mut Context<Self>) {
            if let Some(env) = self
                .settings
                .environments
                .iter_mut()
                .find(|env| env.name == self.settings.active_environment)
            {
                env.variables.retain(|(k, _)| k != key);
            }
            save_settings(&self.settings);
            self.status = ui_text_with(
                &self.settings.ui_language,
                "Removed variable {key}",
                &[("{key}", &format!("{{{{{key}}}}}"))],
            );
            cx.notify();
        }
}
