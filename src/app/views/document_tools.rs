//! Shared document-action controls: toolbar buttons and the JSON/YAML
//! conversion menu used by the editor toolbar and the status bar.

use super::*;
use gpui_kit::component::menu::PopupMenu;

/// How many editor-toolbar controls fit at the current editor width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ToolbarTier {
    /// Icon + label for every control.
    Wide,
    /// Icons only; every control stays visible.
    Compact,
    /// Save and Search stay inline, the rest moves into an overflow menu.
    Overflow,
}

/// Picks the toolbar tier for an editor width, using the centralized
/// breakpoints so layout rules never drift between call sites.
pub(crate) fn toolbar_tier(editor_width: f32) -> ToolbarTier {
    if editor_width < breakpoint::TOOLBAR_OVERFLOW {
        ToolbarTier::Overflow
    } else if editor_width < breakpoint::COMPACT_TOOLBAR {
        ToolbarTier::Compact
    } else {
        ToolbarTier::Wide
    }
}

/// Ghost toolbar button. Below the compact breakpoint the visible label is
/// dropped, while the accessibility name and tooltip always stay.
pub(crate) fn toolbar_button(
    id: impl Into<ElementId>,
    icon: assets::IconName,
    label: impl Into<SharedString>,
    show_label: bool,
    accessibility_label: impl Into<SharedString>,
    tooltip: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    Button::new(id)
        .icon(icon)
        .when(show_label, |button| button.label(label))
        .ghost()
        .small()
        .accessibility_label(accessibility_label)
        .tooltip(tooltip)
        .on_click(on_click)
}

/// 1 px vertical separator between toolbar action groups.
pub(crate) fn toolbar_divider(theme: &Theme) -> Div {
    div()
        .w(px(1.))
        .h(px(space::LG))
        .flex_none()
        .bg(theme.border.opacity(opacity::BORDER))
}

/// Standard interactive row for custom clickable surfaces (tag headers,
/// schema cards, pills…): pointer cursor, optional hover track, focus ring,
/// tab stop, accessible name, and Enter/Space activation mirroring the click
/// handler. Pass `None` for rows that manage their own background.
pub(crate) fn clickable_row(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    theme: &Theme,
    hover_color: Option<Hsla>,
    activate: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let activate = std::rc::Rc::new(activate);
    let click_activate = activate.clone();
    let key_activate = activate;
    let radius = theme.radius;
    let accent = theme.blue;
    h_flex()
        .id(id)
        .cursor_pointer()
        .aria_label(label)
        .focusable()
        .tab_stop(true)
        .when_some(hover_color, |this, hover| {
            this.hover(move |this| this.bg(hover))
        })
        .focus_visible(move |style| {
            style
                .rounded(radius)
                .border_2()
                .border_color(accent)
        })
        .on_click(move |_, window, cx| click_activate(window, cx))
        .on_key_down(move |event, window, cx| {
            if is_activation_key(event) {
                key_activate(window, cx);
            }
        })
}

/// High-contrast section tab for pane headers (e.g., Request Params/Body/Headers
/// and Response Body/Headers/Contract/Timeline).
///
/// Uses three independent cues so the active tab remains unmistakable across
/// dark, light, and high-contrast themes:
/// 1. Distinct active surface (`theme.background`) merging with the pane below
/// 2. 2px `theme.blue` accent underline (>= 5.6:1 contrast across all 35 themes)
/// 3. Semibold `theme.foreground` vs dimmed `theme.muted_foreground` on inactive tabs
pub(crate) fn pane_tab(
    id: impl Into<ElementId>,
    label: String,
    active: bool,
    theme: &Theme,
    activate: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let fg = theme.foreground;
    let muted_fg = theme.muted_foreground;
    let active_bg = theme.background;
    let accent = theme.blue;
    let hover_bg = theme.list_hover;
    let radius = theme.radius;
    clickable_row(id, label.clone(), theme, None, activate)
        .items_center()
        .px_2p5()
        .py_1p5()
        .rounded_t(radius)
        .border_b_2()
        .aria_selected(active)
        .text_sm()
        .when(active, |this| {
            this.bg(active_bg)
                .border_color(accent)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(fg)
        })
        .when(!active, |this| {
            this.border_color(transparent_black())
                .font_weight(FontWeight::NORMAL)
                .text_color(muted_fg)
                .hover(move |this| this.bg(hover_bg).text_color(fg))
        })
        .child(label)
}

/// High-contrast selectable chip/toggle for inline controls (e.g., Pretty/Raw,
/// active environment pills, server variable enum options).
///
/// Uses `theme.blue` border + 12% blue tint + semibold `theme.foreground` when
/// selected (maintaining >= 4.6:1 text contrast on both `background` and `muted`
/// surfaces across all 35 themes).
pub(crate) fn selectable_chip(
    id: impl Into<ElementId>,
    label: String,
    selected: bool,
    theme: &Theme,
    activate: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let fg = theme.foreground;
    let muted_fg = theme.muted_foreground;
    let accent = theme.blue;
    let border = theme.border;
    let hover_bg = theme.list_hover;
    let radius = theme.radius;
    clickable_row(id, label.clone(), theme, None, activate)
        .items_center()
        .px_2()
        .py_0p5()
        .rounded(radius)
        .border_1()
        .aria_selected(selected)
        .text_xs()
        .when(selected, |this| {
            this.bg(accent.opacity(0.12))
                .border_color(accent)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(fg)
        })
        .when(!selected, |this| {
            this.border_color(border)
                .font_weight(FontWeight::NORMAL)
                .text_color(muted_fg)
                .hover(move |this| this.bg(hover_bg).text_color(fg))
        })
        .child(label)
}

/// Small tinted pill with the current problem count, shown on the validate
/// control (or on the overflow trigger when validate lives in the menu).
pub(crate) fn diagnostics_badge(count: usize, theme: &Theme) -> Div {
    div()
        .px(px(space::XS))
        .rounded_full()
        .bg(theme.red.opacity(opacity::BADGE_FILL))
        .text_xs()
        .text_color(theme.red)
        .child(count.to_string())
}

/// Icon, color, short label and tooltip for a validation state. The editor
/// toolbar and the status bar both render from this, so they can never
/// disagree or show a stale "valid" check.
pub(crate) struct ValidationIndicator {
    pub icon: assets::IconName,
    pub color: Hsla,
    pub label: String,
    pub tooltip: String,
}

pub(crate) fn validation_indicator(
    state: ValidationState,
    problem_count: usize,
    ui_language: &str,
    theme: &Theme,
) -> ValidationIndicator {
    let valid_tooltip = ui_text(ui_language, "OpenAPI document is valid");
    let pending_tooltip = ui_text(ui_language, "Validating…");
    match state {
        ValidationState::Idle => ValidationIndicator {
            icon: assets::IconName::Info,
            color: theme.muted_foreground,
            label: String::new(),
            tooltip: ui_text(ui_language, "Not validated yet"),
        },
        ValidationState::Pending => ValidationIndicator {
            icon: assets::IconName::LoaderCircle,
            color: theme.blue,
            label: pending_tooltip.clone(),
            tooltip: pending_tooltip,
        },
        ValidationState::Valid => ValidationIndicator {
            icon: assets::IconName::CircleCheck,
            color: theme.green,
            label: String::new(),
            tooltip: valid_tooltip,
        },
        ValidationState::Problems => ValidationIndicator {
            icon: assets::IconName::TriangleAlert,
            color: theme.red,
            label: problem_count.to_string(),
            tooltip: format!(
                "{problem_count} {}",
                ui_text(ui_language, "OpenAPI problem(s) found")
            ),
        },
        ValidationState::Skipped => ValidationIndicator {
            icon: assets::IconName::Info,
            color: theme.yellow,
            label: ui_text(ui_language, "Skipped"),
            tooltip: ui_text(
                ui_language,
                "Document exceeds the validation size limit; automatic validation skipped",
            ),
        },
        ValidationState::Failed => ValidationIndicator {
            icon: assets::IconName::CircleX,
            color: theme.red,
            label: ui_text(ui_language, "Failed"),
            tooltip: ui_text(ui_language, "Validation failed to run"),
        },
    }
}

/// Items of the JSON/YAML conversion menu, shared by every control that
/// switches the document format so they offer the same actions.
pub(crate) fn format_menu(
    menu: PopupMenu,
    workspace: Entity<Workspace>,
    ui_language: &str,
    current: &'static str,
) -> PopupMenu {
    let json_workspace = workspace.clone();
    let yaml_workspace = workspace;
    menu.accessibility_label(ui_text(ui_language, "Choose document format"))
        .item(
            PopupMenuItem::new(ui_text(ui_language, "Convert to JSON"))
                .checked(current == "json")
                .on_click(move |_, window, app| {
                    let _ = json_workspace.update(app, |this, cx| {
                        this.convert_active("json", window, cx);
                    });
                }),
        )
        .item(
            PopupMenuItem::new(ui_text(ui_language, "Convert to YAML"))
                .checked(current == "yaml")
                .on_click(move |_, window, app| {
                    let _ = yaml_workspace.update(app, |this, cx| {
                        this.convert_active("yaml", window, cx);
                    });
                }),
        )
}
