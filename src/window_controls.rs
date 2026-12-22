//! Window control and tab close button order/position from the platform.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum TabCloseButtonPosition {
    #[default]
    Auto,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WindowControlsPosition {
    Left,
    Right,
}

pub(crate) fn resolve_window_controls_layout(
    setting: TabCloseButtonPosition,
    system_layout: &WindowControlsLayout,
) -> WindowControlsLayout {
    match setting {
        TabCloseButtonPosition::Auto => system_layout.clone(),
        TabCloseButtonPosition::Left => {
            if system_layout.position == WindowControlsPosition::Left {
                system_layout.clone()
            } else {
                default_window_controls_layout(WindowControlsPosition::Left)
            }
        }
        TabCloseButtonPosition::Right => {
            if system_layout.position == WindowControlsPosition::Right {
                system_layout.clone()
            } else {
                default_window_controls_layout(WindowControlsPosition::Right)
            }
        }
    }
}

pub(crate) fn resolve_tab_close_position(
    setting: TabCloseButtonPosition,
    window_controls: &WindowControlsLayout,
) -> WindowControlsPosition {
    match setting {
        TabCloseButtonPosition::Auto => window_controls.position,
        TabCloseButtonPosition::Left => WindowControlsPosition::Left,
        TabCloseButtonPosition::Right => WindowControlsPosition::Right,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WindowControl {
    Minimize,
    Maximize,
    Close,
}

impl WindowControl {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    fn from_gnome_name(name: &str) -> Option<Self> {
        match name.trim() {
            "minimize" => Some(Self::Minimize),
            "maximize" => Some(Self::Maximize),
            "close" => Some(Self::Close),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WindowControlsLayout {
    pub(crate) position: WindowControlsPosition,
    pub(crate) order: Vec<WindowControl>,
}

pub(crate) fn default_window_controls_layout(
    position: WindowControlsPosition,
) -> WindowControlsLayout {
    let order = match position {
        WindowControlsPosition::Left => vec![
            WindowControl::Close,
            WindowControl::Minimize,
            WindowControl::Maximize,
        ],
        WindowControlsPosition::Right => vec![
            WindowControl::Minimize,
            WindowControl::Maximize,
            WindowControl::Close,
        ],
    };
    WindowControlsLayout { position, order }
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn gnome_button_layout(layout: &str) -> Option<WindowControlsLayout> {
    let layout = layout.trim().trim_matches(['\'', '"']);
    let (left, right) = layout.split_once(':')?;
    let parse_side = |side: &str| {
        side.split(',')
            .filter_map(WindowControl::from_gnome_name)
            .collect::<Vec<_>>()
    };
    let left_order = parse_side(left);
    let right_order = parse_side(right);
    let position = match left_order.len().cmp(&right_order.len()) {
        std::cmp::Ordering::Greater => WindowControlsPosition::Left,
        std::cmp::Ordering::Less => WindowControlsPosition::Right,
        std::cmp::Ordering::Equal if left_order.is_empty() => return None,
        std::cmp::Ordering::Equal if left_order.contains(&WindowControl::Close) => {
            WindowControlsPosition::Left
        }
        std::cmp::Ordering::Equal if right_order.contains(&WindowControl::Close) => {
            WindowControlsPosition::Right
        }
        std::cmp::Ordering::Equal => WindowControlsPosition::Left,
    };
    let order = match position {
        WindowControlsPosition::Left => left_order,
        WindowControlsPosition::Right => right_order,
    };
    Some(WindowControlsLayout { position, order })
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn kde_button_layout(kwinrc: &str) -> Option<WindowControlsLayout> {
    let mut in_decoration_section = false;
    let mut left_raw: Option<&str> = None;
    let mut right_raw: Option<&str> = None;
    for raw_line in kwinrc.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_decoration_section = line == "[org.kde.kdecoration2]";
            continue;
        }
        if !in_decoration_section {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            match key.trim() {
                "ButtonsOnLeft" => left_raw = Some(value.trim()),
                "ButtonsOnRight" => right_raw = Some(value.trim()),
                _ => {}
            }
        }
    }
    if left_raw.is_none() && right_raw.is_none() {
        return None;
    }
    let parse_side = |side: Option<&str>| {
        side.unwrap_or_default()
            .chars()
            .filter_map(|ch| match ch {
                'I' => Some(WindowControl::Minimize),
                'A' => Some(WindowControl::Maximize),
                'X' => Some(WindowControl::Close),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let left_order = parse_side(left_raw);
    let right_order = parse_side(right_raw);
    let position = match left_order.len().cmp(&right_order.len()) {
        std::cmp::Ordering::Greater => WindowControlsPosition::Left,
        std::cmp::Ordering::Less => WindowControlsPosition::Right,
        std::cmp::Ordering::Equal if left_order.is_empty() => return None,
        std::cmp::Ordering::Equal if left_order.contains(&WindowControl::Close) => {
            WindowControlsPosition::Left
        }
        std::cmp::Ordering::Equal if right_order.contains(&WindowControl::Close) => {
            WindowControlsPosition::Right
        }
        std::cmp::Ordering::Equal => WindowControlsPosition::Left,
    };
    let order = match position {
        WindowControlsPosition::Left => left_order,
        WindowControlsPosition::Right => right_order,
    };
    Some(WindowControlsLayout { position, order })
}

#[cfg(target_os = "linux")]
fn linux_gnome_window_controls() -> Option<WindowControlsLayout> {
    std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.wm.preferences", "button-layout"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .as_deref()
        .and_then(gnome_button_layout)
}

#[cfg(target_os = "linux")]
fn linux_kde_window_controls() -> Option<WindowControlsLayout> {
    let config_dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".config"))
        })?;
    let contents = std::fs::read_to_string(config_dir.join("kwinrc")).ok()?;
    kde_button_layout(&contents)
}

pub(crate) fn system_window_controls_layout() -> WindowControlsLayout {
    #[cfg(target_os = "macos")]
    {
        default_window_controls_layout(WindowControlsPosition::Left)
    }
    #[cfg(target_os = "linux")]
    {
        let prefer_kde = std::env::var("XDG_CURRENT_DESKTOP")
            .map(|desktop| desktop.to_ascii_uppercase().contains("KDE"))
            .unwrap_or(false);
        let detected = if prefer_kde {
            linux_kde_window_controls().or_else(linux_gnome_window_controls)
        } else {
            linux_gnome_window_controls().or_else(linux_kde_window_controls)
        };
        detected.unwrap_or_else(|| default_window_controls_layout(WindowControlsPosition::Right))
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        default_window_controls_layout(WindowControlsPosition::Right)
    }
}
