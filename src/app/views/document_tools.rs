//! Shared document-action controls: toolbar buttons and the JSON/YAML
//! conversion menu used by the editor toolbar and the status bar.

use super::*;
use gpui_kit::component::menu::PopupMenu;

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
