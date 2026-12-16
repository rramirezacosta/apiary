use std::rc::Rc;

use gpui_kit::{
    component::theme::{Theme, ThemeConfig, ThemeMode},
    px, App,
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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
}

impl ThemePreset {
    pub(crate) fn all() -> [Self; 24] {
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
        }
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
        match self {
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
        }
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
