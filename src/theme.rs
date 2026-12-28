use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc};

use gpui_kit::{
    App,
    component::{
        highlighter::HighlightTheme,
        theme::{Theme, ThemeConfig, ThemeMode},
    },
    px,
};

pub(crate) fn vscode_dark_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/vscode-dark.json"))
            .expect("bundled VS Code dark theme should be valid"),
    )
}

pub(crate) fn vscode_light_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/vscode-light.json"))
            .expect("bundled VS Code light theme should be valid"),
    )
}

pub(crate) fn dracula_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/dracula.json"))
            .expect("bundled Dracula theme should be valid"),
    )
}

pub(crate) fn atom_one_dark_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/atom-one-dark.json"))
            .expect("bundled Atom One Dark theme should be valid"),
    )
}

pub(crate) fn tokyo_night_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/tokyo-night.json"))
            .expect("bundled Tokyo Night theme should be valid"),
    )
}

pub(crate) fn catppuccin_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/catppuccin-mocha.json"))
            .expect("bundled Catppuccin Mocha theme should be valid"),
    )
}

pub(crate) fn gruvbox_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/gruvbox-dark.json"))
            .expect("bundled Gruvbox Dark theme should be valid"),
    )
}

pub(crate) fn ayu_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/ayu-dark.json"))
            .expect("bundled Ayu Dark theme should be valid"),
    )
}

pub(crate) fn nord_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/nord.json"))
            .expect("bundled Nord theme should be valid"),
    )
}

pub(crate) fn nordic_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/nordic.json"))
            .expect("bundled Nordic theme should be valid"),
    )
}

pub(crate) fn dracula_alucard_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/dracula-alucard.json"))
            .expect("bundled Dracula Alucard theme should be valid"),
    )
}

pub(crate) fn atom_one_light_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/atom-one-light.json"))
            .expect("bundled Atom One Light theme should be valid"),
    )
}

pub(crate) fn tokyo_night_storm_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/tokyo-night-storm.json"))
            .expect("bundled Tokyo Night Storm theme should be valid"),
    )
}

pub(crate) fn tokyo_night_light_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/tokyo-night-light.json"))
            .expect("bundled Tokyo Night Light theme should be valid"),
    )
}

pub(crate) fn catppuccin_frappe_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/catppuccin-frappe.json"))
            .expect("bundled Catppuccin Frappe theme should be valid"),
    )
}

pub(crate) fn catppuccin_macchiato_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/catppuccin-macchiato.json"))
            .expect("bundled Catppuccin Macchiato theme should be valid"),
    )
}

pub(crate) fn catppuccin_latte_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/catppuccin-latte.json"))
            .expect("bundled Catppuccin Latte theme should be valid"),
    )
}

pub(crate) fn gruvbox_hard_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/gruvbox-hard.json"))
            .expect("bundled Gruvbox Dark Hard theme should be valid"),
    )
}

pub(crate) fn gruvbox_light_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/gruvbox-light.json"))
            .expect("bundled Gruvbox Light theme should be valid"),
    )
}

pub(crate) fn ayu_mirage_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/ayu-mirage.json"))
            .expect("bundled Ayu Mirage theme should be valid"),
    )
}

pub(crate) fn ayu_light_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/ayu-light.json"))
            .expect("bundled Ayu Light theme should be valid"),
    )
}

pub(crate) fn nord_light_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/nord-light.json"))
            .expect("bundled Nord Light theme should be valid"),
    )
}

pub(crate) fn adwaita_dark_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/adwaita-dark.json"))
            .expect("bundled Adwaita Dark theme should be valid"),
    )
}

pub(crate) fn adwaita_light_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/adwaita-light.json"))
            .expect("bundled Adwaita Light theme should be valid"),
    )
}

pub(crate) fn solarized_dark_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/solarized-dark.json"))
            .expect("bundled Solarized Dark theme should be valid"),
    )
}

pub(crate) fn solarized_light_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/solarized-light.json"))
            .expect("bundled Solarized Light theme should be valid"),
    )
}

pub(crate) fn rose_pine_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/rose-pine.json"))
            .expect("bundled Rosé Pine theme should be valid"),
    )
}

pub(crate) fn rose_pine_dawn_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/rose-pine-dawn.json"))
            .expect("bundled Rosé Pine Dawn theme should be valid"),
    )
}

pub(crate) fn everforest_dark_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/everforest-dark.json"))
            .expect("bundled Everforest Dark theme should be valid"),
    )
}

pub(crate) fn everforest_light_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/everforest-light.json"))
            .expect("bundled Everforest Light theme should be valid"),
    )
}

pub(crate) fn github_dark_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/github-dark.json"))
            .expect("bundled GitHub Dark theme should be valid"),
    )
}

pub(crate) fn github_light_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/github-light.json"))
            .expect("bundled GitHub Light theme should be valid"),
    )
}

pub(crate) fn kanagawa_wave_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/kanagawa-wave.json"))
            .expect("bundled Kanagawa Wave theme should be valid"),
    )
}

pub(crate) fn kanagawa_lotus_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/kanagawa-lotus.json"))
            .expect("bundled Kanagawa Lotus theme should be valid"),
    )
}

pub(crate) fn high_contrast_theme_config() -> Rc<ThemeConfig> {
    Rc::new(
        serde_json::from_str(include_str!("../themes/high-contrast.json"))
            .expect("bundled High Contrast theme should be valid"),
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum ThemePreset {
    #[default]
    VscodeDark,
    VscodeLight,
    Dracula,
    DraculaAlucard,
    AtomOneDark,
    AtomOneLight,
    AdwaitaDark,
    AdwaitaLight,
    TokyoNight,
    TokyoNightStorm,
    TokyoNightLight,
    Catppuccin,
    CatppuccinFrappe,
    CatppuccinMacchiato,
    CatppuccinLatte,
    Gruvbox,
    GruvboxHard,
    GruvboxLight,
    AyuDark,
    AyuMirage,
    AyuLight,
    Nord,
    NordLight,
    Nordic,
    SolarizedDark,
    SolarizedLight,
    RosePine,
    RosePineDawn,
    EverforestDark,
    EverforestLight,
    GitHubDark,
    GitHubLight,
    KanagawaWave,
    KanagawaLotus,
    HighContrast,
}

impl ThemePreset {
    pub(crate) fn all() -> [Self; 35] {
        [
            Self::VscodeDark,
            Self::VscodeLight,
            Self::Dracula,
            Self::DraculaAlucard,
            Self::AtomOneDark,
            Self::AtomOneLight,
            Self::AdwaitaDark,
            Self::AdwaitaLight,
            Self::TokyoNight,
            Self::TokyoNightStorm,
            Self::TokyoNightLight,
            Self::Catppuccin,
            Self::CatppuccinFrappe,
            Self::CatppuccinMacchiato,
            Self::CatppuccinLatte,
            Self::Gruvbox,
            Self::GruvboxHard,
            Self::GruvboxLight,
            Self::AyuDark,
            Self::AyuMirage,
            Self::AyuLight,
            Self::Nord,
            Self::NordLight,
            Self::Nordic,
            Self::SolarizedDark,
            Self::SolarizedLight,
            Self::RosePine,
            Self::RosePineDawn,
            Self::EverforestDark,
            Self::EverforestLight,
            Self::GitHubDark,
            Self::GitHubLight,
            Self::KanagawaWave,
            Self::KanagawaLotus,
            Self::HighContrast,
        ]
    }

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::VscodeDark => "vscode-dark",
            Self::VscodeLight => "vscode-light",
            Self::Dracula => "dracula",
            Self::AtomOneDark => "atom-one-dark",
            Self::TokyoNight => "tokyo-night",
            Self::Catppuccin => "catppuccin-mocha",
            Self::Gruvbox => "gruvbox-dark",
            Self::AyuDark => "ayu-dark",
            Self::Nord => "nord",
            Self::Nordic => "nordic",
            Self::DraculaAlucard => "dracula-alucard",
            Self::AtomOneLight => "atom-one-light",
            Self::TokyoNightStorm => "tokyo-night-storm",
            Self::TokyoNightLight => "tokyo-night-light",
            Self::CatppuccinFrappe => "catppuccin-frappe",
            Self::CatppuccinMacchiato => "catppuccin-macchiato",
            Self::CatppuccinLatte => "catppuccin-latte",
            Self::GruvboxHard => "gruvbox-hard",
            Self::GruvboxLight => "gruvbox-light",
            Self::AyuMirage => "ayu-mirage",
            Self::AyuLight => "ayu-light",
            Self::NordLight => "nord-light",
            Self::AdwaitaDark => "adwaita-dark",
            Self::AdwaitaLight => "adwaita-light",
            Self::SolarizedDark => "solarized-dark",
            Self::SolarizedLight => "solarized-light",
            Self::RosePine => "rose-pine",
            Self::RosePineDawn => "rose-pine-dawn",
            Self::EverforestDark => "everforest-dark",
            Self::EverforestLight => "everforest-light",
            Self::GitHubDark => "github-dark",
            Self::GitHubLight => "github-light",
            Self::KanagawaWave => "kanagawa-wave",
            Self::KanagawaLotus => "kanagawa-lotus",
            Self::HighContrast => "high-contrast",
        }
    }

    pub(crate) fn from_id(id: &str) -> Option<Self> {
        Self::all().into_iter().find(|preset| preset.id() == id)
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::VscodeDark => "VS Code Dark+",
            Self::VscodeLight => "VS Code Light+",
            Self::Dracula => "Dracula",
            Self::AtomOneDark => "Atom One Dark",
            Self::TokyoNight => "Tokyo Night",
            Self::Catppuccin => "Catppuccin Mocha",
            Self::Gruvbox => "Gruvbox Dark",
            Self::AyuDark => "Ayu Dark",
            Self::Nord => "Nord",
            Self::Nordic => "Nordic",
            Self::DraculaAlucard => "Dracula Alucard",
            Self::AtomOneLight => "Atom One Light",
            Self::TokyoNightStorm => "Tokyo Night Storm",
            Self::TokyoNightLight => "Tokyo Night Light",
            Self::CatppuccinFrappe => "Catppuccin Frappe",
            Self::CatppuccinMacchiato => "Catppuccin Macchiato",
            Self::CatppuccinLatte => "Catppuccin Latte",
            Self::GruvboxHard => "Gruvbox Dark Hard",
            Self::GruvboxLight => "Gruvbox Light",
            Self::AyuMirage => "Ayu Mirage",
            Self::AyuLight => "Ayu Light",
            Self::NordLight => "Nord Light",
            Self::AdwaitaDark => "Adwaita Dark",
            Self::AdwaitaLight => "Adwaita Light",
            Self::SolarizedDark => "Solarized Dark",
            Self::SolarizedLight => "Solarized Light",
            Self::RosePine => "Rosé Pine",
            Self::RosePineDawn => "Rosé Pine Dawn",
            Self::EverforestDark => "Everforest Dark",
            Self::EverforestLight => "Everforest Light",
            Self::GitHubDark => "GitHub Dark",
            Self::GitHubLight => "GitHub Light",
            Self::KanagawaWave => "Kanagawa Wave",
            Self::KanagawaLotus => "Kanagawa Lotus",
            Self::HighContrast => "High Contrast",
        }
    }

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

    pub(crate) fn is_dark(self) -> bool {
        !matches!(
            self,
            Self::VscodeLight
                | Self::DraculaAlucard
                | Self::AtomOneLight
                | Self::TokyoNightLight
                | Self::CatppuccinLatte
                | Self::GruvboxLight
                | Self::AyuLight
                | Self::NordLight
                | Self::AdwaitaLight
                | Self::SolarizedLight
                | Self::RosePineDawn
                | Self::EverforestLight
                | Self::GitHubLight
                | Self::KanagawaLotus
        )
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
            let config = match self {
                Self::VscodeDark => vscode_dark_theme_config(),
                Self::VscodeLight => vscode_light_theme_config(),
                Self::Dracula => dracula_theme_config(),
                Self::AtomOneDark => atom_one_dark_theme_config(),
                Self::TokyoNight => tokyo_night_theme_config(),
                Self::Catppuccin => catppuccin_theme_config(),
                Self::Gruvbox => gruvbox_theme_config(),
                Self::AyuDark => ayu_theme_config(),
                Self::Nord => nord_theme_config(),
                Self::Nordic => nordic_theme_config(),
                Self::DraculaAlucard => dracula_alucard_theme_config(),
                Self::AtomOneLight => atom_one_light_theme_config(),
                Self::TokyoNightStorm => tokyo_night_storm_theme_config(),
                Self::TokyoNightLight => tokyo_night_light_theme_config(),
                Self::CatppuccinFrappe => catppuccin_frappe_theme_config(),
                Self::CatppuccinMacchiato => catppuccin_macchiato_theme_config(),
                Self::CatppuccinLatte => catppuccin_latte_theme_config(),
                Self::GruvboxHard => gruvbox_hard_theme_config(),
                Self::GruvboxLight => gruvbox_light_theme_config(),
                Self::AyuMirage => ayu_mirage_theme_config(),
                Self::AyuLight => ayu_light_theme_config(),
                Self::NordLight => nord_light_theme_config(),
                Self::AdwaitaDark => adwaita_dark_theme_config(),
                Self::AdwaitaLight => adwaita_light_theme_config(),
                Self::SolarizedDark => solarized_dark_theme_config(),
                Self::SolarizedLight => solarized_light_theme_config(),
                Self::RosePine => rose_pine_theme_config(),
                Self::RosePineDawn => rose_pine_dawn_theme_config(),
                Self::EverforestDark => everforest_dark_theme_config(),
                Self::EverforestLight => everforest_light_theme_config(),
                Self::GitHubDark => github_dark_theme_config(),
                Self::GitHubLight => github_light_theme_config(),
                Self::KanagawaWave => kanagawa_wave_theme_config(),
                Self::KanagawaLotus => kanagawa_lotus_theme_config(),
                Self::HighContrast => high_contrast_theme_config(),
            };
            map.insert(self, config.clone());
            config
        })
    }
}
// ---- next extracted chunk ----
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
// ---- next extracted chunk ----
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
