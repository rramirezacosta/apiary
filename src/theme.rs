use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc};

use gpui_kit::{
    App,
    component::{
        highlighter::HighlightTheme,
        theme::{Theme, ThemeConfig, ThemeMode},
    },
    px,
};

macro_rules! define_theme_presets {
    (
        $(
            $(#[$meta:meta])*
            $variant:ident => ($id:literal, $label:literal, $is_dark:literal)
        ),+ $(,)?
    ) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
        pub(crate) enum ThemePreset {
            $(
                $(#[$meta])*
                $variant,
            )+
        }

        impl ThemePreset {
            pub(crate) fn all() -> [Self; 35] {
                [$(Self::$variant),+]
            }

            pub(crate) fn id(self) -> &'static str {
                match self {
                    $(Self::$variant => $id,)+
                }
            }

            pub(crate) fn from_id(id: &str) -> Option<Self> {
                Self::all().into_iter().find(|preset| preset.id() == id)
            }

            pub(crate) fn label(self) -> &'static str {
                match self {
                    $(Self::$variant => $label,)+
                }
            }

            pub(crate) fn is_dark(self) -> bool {
                match self {
                    $(Self::$variant => $is_dark,)+
                }
            }

            fn raw_json(self) -> &'static str {
                match self {
                    $(Self::$variant => include_str!(concat!("../themes/", $id, ".json")),)+
                }
            }
        }
    };
}

define_theme_presets! {
    #[default]
    VscodeDark => ("vscode-dark", "VS Code Dark+", true),
    VscodeLight => ("vscode-light", "VS Code Light+", false),
    Dracula => ("dracula", "Dracula", true),
    DraculaAlucard => ("dracula-alucard", "Dracula Alucard", false),
    AtomOneDark => ("atom-one-dark", "Atom One Dark", true),
    AtomOneLight => ("atom-one-light", "Atom One Light", false),
    AdwaitaDark => ("adwaita-dark", "Adwaita Dark", true),
    AdwaitaLight => ("adwaita-light", "Adwaita Light", false),
    TokyoNight => ("tokyo-night", "Tokyo Night", true),
    TokyoNightStorm => ("tokyo-night-storm", "Tokyo Night Storm", true),
    TokyoNightLight => ("tokyo-night-light", "Tokyo Night Light", false),
    Catppuccin => ("catppuccin-mocha", "Catppuccin Mocha", true),
    CatppuccinFrappe => ("catppuccin-frappe", "Catppuccin Frappe", true),
    CatppuccinMacchiato => ("catppuccin-macchiato", "Catppuccin Macchiato", true),
    CatppuccinLatte => ("catppuccin-latte", "Catppuccin Latte", false),
    Gruvbox => ("gruvbox-dark", "Gruvbox Dark", true),
    GruvboxHard => ("gruvbox-hard", "Gruvbox Dark Hard", true),
    GruvboxLight => ("gruvbox-light", "Gruvbox Light", false),
    AyuDark => ("ayu-dark", "Ayu Dark", true),
    AyuMirage => ("ayu-mirage", "Ayu Mirage", true),
    AyuLight => ("ayu-light", "Ayu Light", false),
    Nord => ("nord", "Nord", true),
    NordLight => ("nord-light", "Nord Light", false),
    Nordic => ("nordic", "Nordic", true),
    SolarizedDark => ("solarized-dark", "Solarized Dark", true),
    SolarizedLight => ("solarized-light", "Solarized Light", false),
    RosePine => ("rose-pine", "Rosé Pine", true),
    RosePineDawn => ("rose-pine-dawn", "Rosé Pine Dawn", false),
    EverforestDark => ("everforest-dark", "Everforest Dark", true),
    EverforestLight => ("everforest-light", "Everforest Light", false),
    GitHubDark => ("github-dark", "GitHub Dark", true),
    GitHubLight => ("github-light", "GitHub Light", false),
    KanagawaWave => ("kanagawa-wave", "Kanagawa Wave", true),
    KanagawaLotus => ("kanagawa-lotus", "Kanagawa Lotus", false),
    HighContrast => ("high-contrast", "High Contrast", true),
}

#[cfg(test)]
pub(crate) fn vscode_dark_theme_config() -> Rc<ThemeConfig> {
    ThemePreset::VscodeDark.config()
}

#[cfg(test)]
pub(crate) fn vscode_light_theme_config() -> Rc<ThemeConfig> {
    ThemePreset::VscodeLight.config()
}

impl ThemePreset {
    /// The editor highlight theme this preset defines on its own, if any.
    /// Used by the separate code-editor theme setting.
    pub(crate) fn highlight_theme(self) -> Option<Arc<HighlightTheme>> {
        thread_local! {
            static CACHE: RefCell<HashMap<ThemePreset, Option<Arc<HighlightTheme>>>> =
                RefCell::new(HashMap::new());
        }
        CACHE.with(|cache| {
            let mut map = cache.borrow_mut();
            if let Some(existing) = map.get(&self) {
                return existing.clone();
            }
            let config = self.config();
            let built = config.highlight.clone().map(|style| {
                // `HighlightTheme` is non-exhaustive: clone the matching default and
                // override its fields instead of building it literally.
                let template = if config.mode.is_dark() {
                    HighlightTheme::default_dark()
                } else {
                    HighlightTheme::default_light()
                };
                let mut highlight = (*template).clone();
                highlight.name = config.name.to_string();
                highlight.appearance = config.mode;
                highlight.style = style;
                Arc::new(highlight)
            });
            map.insert(self, built.clone());
            built
        })
    }

    /// The default preset of the opposite mode, used by Toggle Theme.
    pub(crate) fn opposite_default(self) -> Self {
        if self.is_dark() {
            Self::VscodeLight
        } else {
            Self::VscodeDark
        }
    }

    pub(crate) fn config(self) -> Rc<ThemeConfig> {
        thread_local! {
            static CACHE: RefCell<HashMap<ThemePreset, Rc<ThemeConfig>>> =
                RefCell::new(HashMap::new());
        }
        CACHE.with(|cache| {
            let mut map = cache.borrow_mut();
            if let Some(config) = map.get(&self) {
                return config.clone();
            }
            let config = Rc::new(
                serde_json::from_str::<ThemeConfig>(self.raw_json()).unwrap_or_else(|error| {
                    panic!("bundled {} theme should be valid: {error}", self.label())
                }),
            );
            map.insert(self, config.clone());
            config
        })
    }
}

pub(crate) fn apply_theme_preset(cx: &mut App, preset: ThemePreset) {
    Theme::change(
        if preset.is_dark() {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        None,
        cx,
    );
    let theme_config = preset.config();
    Theme::update(cx, |theme| theme.apply_config(&theme_config));
    set_window_corner_radius(cx);
}

pub(crate) fn set_window_corner_radius(cx: &mut App) {
    Theme::update(cx, |theme| theme.window_radius = px(16.));
}

/// Applies user-chosen font families on top of the active theme preset.
/// Empty strings keep the theme's bundled defaults.
pub(crate) fn apply_font_overrides(cx: &mut App, ui_font_family: &str, editor_font_family: &str) {
    let ui_font = ui_font_family.trim().to_string();
    let editor_font = editor_font_family.trim().to_string();
    if ui_font.is_empty() && editor_font.is_empty() {
        return;
    }
    Theme::update(cx, |theme| {
        if !ui_font.is_empty() {
            theme.font_family = ui_font.clone().into();
        }
        if !editor_font.is_empty() {
            theme.mono_font_family = editor_font.clone().into();
        }
    });
}
