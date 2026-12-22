//! Shared visual tokens for Apiary's UI.
//!
//! Every value is a plain number so this module stays independent of GPUI:
//! call sites wrap them with `px(...)`. Keep this file the single source of
//! truth for spacing, type, chrome, radii, motion and opacity. If a value is
//! needed twice, add it here instead of repeating a magic number.
//!
//! Tokens are adopted incrementally: unused entries stay here as the canonical
//! scale so new UI can pick from them instead of inventing another value.
#![allow(dead_code)]

/// Spacing scale (4 px base) for padding, gaps and margins.
pub(crate) mod space {
    pub const XS: f32 = 4.;
    pub const SM: f32 = 8.;
    pub const MD: f32 = 12.;
    pub const LG: f32 = 16.;
    pub const XL: f32 = 24.;
    pub const XXL: f32 = 32.;
}

/// Type ramp. `MICRO` is the smallest legible size; `DISPLAY` is reserved for
/// the welcome screen.
pub(crate) mod text {
    pub const MICRO: f32 = 11.;
    pub const CAPTION: f32 = 12.;
    pub const BODY: f32 = 13.;
    pub const BODY_LG: f32 = 14.;
    pub const TITLE: f32 = 16.;
    pub const PAGE: f32 = 20.;
    pub const DISPLAY: f32 = 24.;
}

/// Window chrome sizes, in logical pixels.
pub(crate) mod chrome {
    /// Tab / title strip at the top of the window.
    ///
    /// Windows uses its native caption height; other platforms keep the
    /// roomier strip that fits the rounded tab pills.
    #[cfg(target_os = "windows")]
    pub const TAB_BAR: f32 = 32.;
    /// Tab / title strip at the top of the window.
    #[cfg(not(target_os = "windows"))]
    pub const TAB_BAR: f32 = 38.;
    /// Height of an individual tab pill inside the tab strip.
    ///
    /// On Windows the pill leaves a pixel of the native caption on each side.
    #[cfg(target_os = "windows")]
    pub const TAB: f32 = 26.;
    /// Height of an individual tab pill inside the tab strip.
    #[cfg(not(target_os = "windows"))]
    pub const TAB: f32 = 28.;
    /// Square slot at the end of a tab holding its close button or dirty dot.
    pub const TAB_TRAILING: f32 = 22.;
    /// Diameter of the status dots inside tabs (dirty, outcome, method).
    pub const TAB_DOT: f32 = 6.;
    /// Diameter of the indicator dots in the status bar (e.g. macro recording).
    pub const STATUS_DOT: f32 = 6.;
    /// Height of the breadcrumb row above the editor.
    pub const BREADCRUMB: f32 = 24.;
    /// Status bar at the bottom of the window.
    pub const STATUS_BAR: f32 = 26.;
    /// Width of a window control button (minimize / maximize / close).
    ///
    /// Matches the Windows caption button width on Windows and stays square
    /// elsewhere.
    #[cfg(target_os = "windows")]
    pub const WINDOW_CONTROL_WIDTH: f32 = 46.;
    /// Width of a window control button (minimize / maximize / close).
    #[cfg(not(target_os = "windows"))]
    pub const WINDOW_CONTROL_WIDTH: f32 = 28.;
    /// Height of a window control button (minimize / maximize / close).
    #[cfg(target_os = "windows")]
    pub const WINDOW_CONTROL_HEIGHT: f32 = 32.;
    /// Height of a window control button (minimize / maximize / close).
    #[cfg(not(target_os = "windows"))]
    pub const WINDOW_CONTROL_HEIGHT: f32 = 28.;
    /// Height of compact toolbar buttons and inputs.
    pub const CONTROL: f32 = 26.;
    /// Width of the drag region between tabs and window controls.
    pub const DRAG_REGION: f32 = 140.;
    /// Width of the fade that softens a clipped tab at the strip's right edge.
    pub const TAB_FADE: f32 = 24.;
    /// Pointer travel, in logical pixels, before a press becomes a window drag.
    pub const DRAG_THRESHOLD: f32 = 4.;
}

/// Radii not supplied by the active theme.
pub(crate) mod radius {
    /// Floating chips and the preview toggle.
    pub const FLOATING: f32 = 8.;
    /// Corner radius of window control buttons: square like the native
    /// Windows caption buttons, circular elsewhere.
    #[cfg(target_os = "windows")]
    pub const WINDOW_CONTROL: f32 = 0.;
    /// Corner radius of window control buttons: half of
    /// `chrome::WINDOW_CONTROL_HEIGHT`, for circular window buttons.
    #[cfg(not(target_os = "windows"))]
    pub const WINDOW_CONTROL: f32 = 14.;
}

/// Motion. One easing (`ease_out_cubic`) is used for every transition.
pub(crate) mod motion {
    use std::time::Duration;

    pub const FAST: Duration = Duration::from_millis(120);
    pub const BASE: Duration = Duration::from_millis(180);
    pub const SLOW: Duration = Duration::from_millis(240);
}

/// Opacity levels for borders and tinted badge fills.
pub(crate) mod opacity {
    pub const BORDER_SUBTLE: f32 = 0.6;
    pub const BORDER: f32 = 0.8;
    pub const BADGE_FILL: f32 = 0.15;
    /// Accent tint marking the active tab's hairline border on dark surfaces.
    pub const ACCENT_BORDER: f32 = 0.35;
    /// Accent tint for light surfaces, where a translucent accent washes out.
    pub const ACCENT_BORDER_LIGHT: f32 = 0.55;
}

/// Layout breakpoints, in logical pixels.
pub(crate) mod breakpoint {
    /// Below this width the preview collapses and the pane switcher appears.
    pub const NARROW: f32 = 980.;
    /// Below this editor width toolbar buttons drop their labels.
    pub const COMPACT_TOOLBAR: f32 = 560.;
    /// Below this editor width secondary toolbar actions move into an
    /// overflow menu so the row never wraps.
    pub const TOOLBAR_OVERFLOW: f32 = 360.;
}

/// Centered overlay surfaces (keyboard-shortcuts dialog).
pub(crate) mod overlay {
    /// Width of the overlay panel.
    pub const WIDTH: f32 = 520.;
    /// Height at which the overlay content starts scrolling.
    pub const MAX_HEIGHT: f32 = 620.;
}

/// Welcome screen layout dimensions, in logical pixels.
pub(crate) mod welcome {
    /// Logical square size of the embedded Apiary app logo.
    pub const LOGO_SIZE: f32 = 80.;
    /// Maximum width of the centered welcome content column.
    pub const MAX_WIDTH: f32 = 720.;
    /// Below this window width, the secondary action cards stack vertically.
    pub const COMPACT_WIDTH: f32 = 680.;
}
