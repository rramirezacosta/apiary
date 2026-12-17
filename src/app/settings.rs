//! Application settings: model, persistence and settings actions.

use super::*;

/// Serde default for settings that opt into new behavior when absent from an
/// older settings file.
fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct AppSettings {    pub dark_theme: bool,
    pub theme_preset: String,
    pub vim_mode: bool,
    /// Insert-mode Ctrl chords go to Vim instead of the editor's GUI
    /// shortcuts (clipboard chords are always kept by the host).
    #[serde(default = "default_true")]
    pub vim_owns_ctrl_keys: bool,
    pub show_line_numbers: bool,
    pub editor_font_size: u8,
    pub editor_line_spacing_percent: u8,
    pub ui_language: String,
    pub show_preview: bool,
    pub recent_files: Vec<PathBuf>,
    pub open_files: Vec<PathBuf>,
    pub active_file: Option<PathBuf>,
    pub validation_limit_mb: usize,
    pub request_timeout_seconds: u64,
    pub preview_width: f32,
    pub problems_panel_height: f32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            dark_theme: false,
            theme_preset: String::new(),
            vim_mode: false,
            vim_owns_ctrl_keys: true,
            show_line_numbers: true,
            editor_font_size: 14,
            editor_line_spacing_percent: 150,
            ui_language: "en".to_string(),
            show_preview: true,
            recent_files: Vec::new(),
            open_files: Vec::new(),
            active_file: None,
            validation_limit_mb: 10,
            request_timeout_seconds: 10,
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
    settings.validation_limit_mb = settings.validation_limit_mb.clamp(1, 100);
    settings.request_timeout_seconds = settings.request_timeout_seconds.clamp(1, 300);
    settings.editor_font_size = settings.editor_font_size.clamp(EDITOR_FONT_SIZE_MIN, EDITOR_FONT_SIZE_MAX);
    settings.editor_line_spacing_percent = settings
        .editor_line_spacing_percent
        .clamp(EDITOR_LINE_SPACING_MIN, EDITOR_LINE_SPACING_MAX);
    settings.problems_panel_height = settings.problems_panel_height.clamp(110., 480.);
    if !matches!(settings.ui_language.as_str(), "en" | "es") {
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
        pub(super) fn apply_limits(&mut self, cx: &mut Context<Self>) {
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
            self.settings.validation_limit_mb = validation_limit;
            self.settings.request_timeout_seconds = timeout;
            save_settings(&self.settings);
            match reqwest::Client::builder()
                .timeout(Duration::from_secs(timeout))
                .build()
            {
                Ok(client) => {
                    self.http_client = client;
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

        pub(super) fn apply_editor_appearance(&mut self, cx: &mut Context<Self>) {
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
            } else if self.settings.ui_language == "es" {
                "Modo Vim desactivado".to_string()
            } else {
                "Vim mode disabled".to_string()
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
            for document in &mut self.documents {
                document
                    .vim_engine
                    .set_number(show_line_numbers);
                document.editor.update(cx, |state, cx| {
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

        pub(super) fn on_set_ui_language(&mut self, language: &str, cx: &mut Context<Self>) {
            self.settings.ui_language = language.to_string();
            save_settings(&self.settings);
            self.status = if language == "es" {
                "Idioma de la interfaz: Español".to_string()
            } else {
                "Interface language: English".to_string()
            };
            cx.notify();
            cx.refresh_windows();
        }

        pub(super) fn set_theme_preset(&mut self, preset: ThemePreset, cx: &mut Context<Self>) {
            self.settings.theme_preset = preset.id().to_string();
            self.settings.dark_theme = preset.is_dark();
            apply_theme_preset(cx, preset);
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

        pub(super) fn on_show_settings(&mut self, _: &ShowSettings, _: &mut Window, cx: &mut Context<Self>) {
            self.settings_feedback = None;
            self.settings_tab_open = true;
            self.settings_tab_active = true;
            cx.notify();
        }
}
