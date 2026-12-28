//! Request history section inside the preview pane.

use super::super::*;

impl Workspace {
    pub(crate) fn render_history_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let request_history = self.request_history.clone();
        let ui_language = self.settings.ui_language.clone();
        let mono_font = cx.theme().mono_font_family.clone();
        let muted_foreground = cx.theme().muted_foreground;
        let mut preview_body = v_flex();
        preview_body = preview_body.child(
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(section_label_owned(
                                ui_text(&ui_language, "Recent requests"),
                                cx.theme().foreground,
                            ))
                            .when(!request_history.is_empty(), |this| {
                                this.child(
                                    Button::new("clear-preview-history")
                                        .icon(assets::IconName::Trash)
                                        .label(ui_text(&ui_language, "Clear history"))
                                        .ghost()
                                        .small()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.request_history.clear();
                                            save_request_history(&this.request_history);
                                            this.status = ui_text(
                                                &this.settings.ui_language,
                                                "Request history cleared",
                                            );
                                            cx.notify();
                                        })),
                                )
                            }),
                    )
                    .child(div().text_sm().text_color(muted_foreground).child(ui_text(
                        &ui_language,
                        "Reopens the operation with saved non-sensitive request details. Credentials are never stored; review before sending.",
                    )))
                    .when(request_history.is_empty(), |this| {
                        this.child(empty_state(
                            assets::IconName::Send,
                            ui_text(&ui_language, "No requests yet"),
                            ui_text(&ui_language, "Send a request from an endpoint to see it here."),
                            Vec::new(),
                            cx.theme(),
                        ))
                    })
                    .children(request_history.iter().take(50).enumerate().map(|(index, entry)| {
                        let method = entry.method.clone();
                        let path = entry.operation_path.clone();
                        let operation_url = entry.url.clone();
                        let status = entry.status.clone();
                        let timestamp = entry.timestamp;
                        let history_now = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_secs();
                        let history_relative = relative_history_time(
                            timestamp,
                            history_now,
                            &ui_language,
                        );
                        let history_status_color =
                            status_color(&status, cx.theme());
                        let history_content = h_flex()
                            .w_full()
                            .items_center()
                            .gap_2()
                            .child(
                                method_badge(&method, cx.theme())
                                    .min_w(px(58.))
                                    .px_2()
                                    .py_1(),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_sm()
                                            .truncate()
                                            .child(path.clone()),
                                    )
                                    .child(
                                        div()
                                            .font_family(mono_font.clone())
                                            .text_xs()
                                            .text_color(muted_foreground)
                                            .truncate()
                                            .child(operation_url.clone()),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .flex_none()
                                    .items_end()
                                    .gap_1()
                                    .child(status_chip(
                                        if method.eq_ignore_ascii_case("grpc") {
                                            format!("gRPC {status}")
                                        } else {
                                            format!("HTTP {status}")
                                        },
                                        history_status_color,
                                    ))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted_foreground)
                                            .child(history_relative),
                                    ),
                            )
                            .child(
                                Button::new(format!("delete-history-{timestamp}-{index}"))
                                    .icon(assets::IconName::X)
                                    .ghost()
                                    .xsmall()
                                    .tooltip(ui_text(&ui_language, "Remove"))
                                    .accessibility_label(ui_text(&ui_language, "Remove"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if index < this.request_history.len() {
                                            this.request_history.remove(index);
                                            save_request_history(&this.request_history);
                                            cx.notify();
                                        }
                                    })),
                            );
                        let history_radius = cx.theme().radius_lg;
                        let history_focus = cx.theme().blue;
                        let activate_history = {
                            let entry = entry.clone();
                            move |this: &mut Workspace,
                                  window: &mut Window,
                                  cx: &mut Context<Workspace>| {
                                this.replay_history_entry(&entry, window, cx);
                            }
                        };
                        let status_label = if method.eq_ignore_ascii_case("grpc") {
                            format!("gRPC {status}")
                        } else {
                            format!("HTTP {status}")
                        };
                        let hover_bg = cx.theme().list_hover;
                        panel_card(cx.theme())
                            .w_full()
                            .id(format!("history-{timestamp}-{method}-{index}"))
                            .cursor_pointer()
                            .aria_label(format!("{method} {path} · {status_label}"))
                            .hover(move |this| this.bg(hover_bg))
                            .focusable()
                            .tab_stop(true)
                            .focus_visible(move |style| {
                                style
                                    .rounded(history_radius)
                                    .border_2()
                                    .border_color(history_focus)
                            })
                            .on_key_down(cx.listener({
                                let activate = activate_history.clone();
                                move |this, event: &KeyDownEvent, window, cx| {
                                    if is_activation_key(event) {
                                        activate(this, window, cx);
                                    }
                                }
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                activate_history(this, window, cx)
                            }))
                            .child(history_content)
                    })),
            );
        preview_body.into_any_element()
    }
}
