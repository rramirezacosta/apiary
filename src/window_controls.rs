//! Window control button order/position from the platform (GNOME on Linux).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WindowControlsPosition {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WindowControl {
    Minimize,
    Maximize,
    Close,
}

impl WindowControl {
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

pub(crate) fn default_window_controls_layout(position: WindowControlsPosition) -> WindowControlsLayout {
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

pub(crate) fn system_window_controls_layout() -> WindowControlsLayout {
    #[cfg(target_os = "macos")]
    {
        default_window_controls_layout(WindowControlsPosition::Left)
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.wm.preferences", "button-layout"])
            .output()
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .as_deref()
            .and_then(gnome_button_layout)
            .unwrap_or_else(|| default_window_controls_layout(WindowControlsPosition::Right))
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        default_window_controls_layout(WindowControlsPosition::Right)
    }
}
