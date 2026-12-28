//! Preview pane: overview header, filterable endpoints, operation cards, schemas, and history.

mod endpoint_list;
mod history;
mod operation_card;
mod schemas;

use super::*;

/// Compact filter pill used by the preview's method row and deprecated
/// toggle: tinted fill and border in the item's own color when selected,
/// quiet outline otherwise.
fn filter_pill(
    id: impl Into<ElementId>,
    label: String,
    count: Option<usize>,
    color: Hsla,
    selected: bool,
    theme: &Theme,
    activate: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let border = theme.border;
    let idle_fg = theme.muted_foreground;
    clickable_row(id, label.clone(), theme, None, activate)
        .items_center()
        .gap_1()
        .px_2()
        .py_0p5()
        .rounded_full()
        .border_1()
        .text_xs()
        .font_features(tabular_numbers())
        .when(selected, |this| {
            this.bg(color.opacity(0.18))
                .border_color(color.opacity(0.7))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color)
        })
        .when(!selected, |this| {
            this.border_color(border.opacity(0.8))
                .font_weight(FontWeight::MEDIUM)
                .text_color(idle_fg)
                .hover(move |this| {
                    this.bg(color.opacity(0.12))
                        .border_color(color.opacity(0.5))
                        .text_color(color)
                })
        })
        .child(label)
        .when_some(count, |this, count| {
            this.child(
                div()
                    .text_xs()
                    .font_features(tabular_numbers())
                    .text_color(if selected { color } else { idle_fg })
                    .child(count.to_string()),
            )
        })
        .into_any_element()
}

impl Workspace {
    pub(crate) fn render_preview_pane(
        &mut self,
        document_id: u64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let document = self
            .documents
            .iter()
            .find(|document| document.id == document_id);
        let api_info = document.and_then(|document| document.api_info.clone());
        let operations = document
            .map(|document| document.operations.clone())
            .unwrap_or_default();
        let collapsed_tags = document
            .map(|document| document.collapsed_tags.clone())
            .unwrap_or_default();
        let validation_pending =
            document.is_some_and(|document| document.validation_state.is_pending());
        let spec_normalized = document
            .and_then(|document| document.spec_document.as_ref())
            .is_some_and(|spec| spec.is_normalized());
        let is_proto = document.is_some_and(|document| document.language == "proto");
        let spec_version = document
            .and_then(|document| document.spec_document.as_ref())
            .map(|spec| spec.version_label().to_string())
            .or_else(|| is_proto.then(|| ui_text(&self.settings.ui_language, "Protobuf")))
            .or_else(|| {
                document
                    .is_some_and(|document| document.is_graphql)
                    .then(|| "GraphQL".to_string())
            })
            .unwrap_or_else(|| ui_text(&self.settings.ui_language, "Not recognized as OpenAPI"));
        let api_title = api_info
            .as_ref()
            .map(|info| info.title.clone())
            .unwrap_or_else(|| {
                document
                    .map(|document| document.title.clone())
                    .unwrap_or_default()
            });
        let can_fetch_graphql_schema = document.is_some_and(|document| document.is_graphql)
            && api_info
                .as_ref()
                .is_some_and(|info| !info.servers.is_empty());
        let attached_schema =
            document.is_some_and(|document| document.attached_schema.borrow().is_some());
        let attached_schema_source = document
            .and_then(|document| document.attached_schema_source.clone())
            .unwrap_or_default();
        let filter_value = self.operation_filter.read(cx).value().to_string();
        let filter = filter_value.trim().to_lowercase();
        let method_filter = self.method_filter.clone();
        let deprecated_only = self.deprecated_only;
        let request_history = self.request_history.clone();
        let ui_language = self.settings.ui_language.clone();
        let theme = cx.theme().clone();
        let border = theme.border;
        let tab_border = theme.border;
        let tab_background = theme.background;
        let muted_foreground = theme.muted_foreground;
        let mono_font = theme.mono_font_family.clone();
        let preview_nav = h_flex()
            .w_full()
            .gap_1()
            .p_1()
            .rounded(theme.radius_lg)
            .bg(theme.muted)
            .children(
                [
                    (
                        PreviewSection::Endpoints,
                        "endpoints",
                        ui_text(&self.settings.ui_language, "Endpoints"),
                        operations.len(),
                    ),
                    (
                        PreviewSection::Schemas,
                        "schemas",
                        ui_text(&self.settings.ui_language, "Schemas"),
                        api_info
                            .as_ref()
                            .map(|info| info.schemas.len())
                            .unwrap_or(0),
                    ),
                    (
                        PreviewSection::History,
                        "history",
                        ui_text(&self.settings.ui_language, "History"),
                        request_history.len(),
                    ),
                ]
                .into_iter()
                .map(|(section, slug, label, count)| {
                    let selected = self.preview_section == section;
                    let nav_workspace = cx.entity();
                    let hover_bg = theme.list_hover;
                    let active_bg = theme.background;
                    let active_fg = theme.foreground;
                    let idle_fg = theme.muted_foreground;
                    let nav_border = theme.border;
                    let nav_radius = theme.radius;
                    clickable_row(
                        format!("preview-section-{slug}"),
                        label.clone(),
                        &theme,
                        None,
                        move |_, cx| {
                            nav_workspace.update(cx, |this, cx| {
                                this.preview_section = section;
                                cx.notify();
                            });
                        },
                    )
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded(nav_radius)
                    .when(selected, |this| {
                        this.bg(active_bg)
                            .border_1()
                            .border_color(nav_border)
                            .shadow_2xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(active_fg)
                    })
                    .when(!selected, |this| {
                        this.font_weight(FontWeight::MEDIUM)
                            .text_color(idle_fg)
                            .hover(move |this| this.bg(hover_bg).text_color(active_fg))
                    })
                    .child(label)
                    .child(
                        div()
                            .text_xs()
                            .font_features(tabular_numbers())
                            .text_color(if selected { active_fg } else { idle_fg })
                            .child(count.to_string()),
                    )
                }),
            );

        let mut preview = v_flex()
            .size_full()
            .min_h_0()
            .border_l_1()
            .border_color(tab_border)
            .bg(tab_background)
            .child(
                v_flex()
                    .w_full()
                    .gap_1()
                    .px_4()
                    .pt_4()
                    .pb_3()
                    .border_b_1()
                    .border_color(border)
                    .child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().min_w_0().truncate().child(page_title(api_title)))
                            .when_some(
                                api_info.as_ref().filter(|info| !info.version.is_empty()),
                                |this, info| {
                                    this.child(
                                        div()
                                            .flex_none()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded_full()
                                            .border_1()
                                            .border_color(border)
                                            .text_xs()
                                            .text_color(muted_foreground)
                                            .child(if info.version.starts_with('v')
                                                || info.version.starts_with("proto")
                                            {
                                                info.version.clone()
                                            } else {
                                                format!("v{}", info.version)
                                            }),
                                    )
                                },
                            )
                            .when(validation_pending, |this| {
                                this.child(
                                    h_flex()
                                        .flex_none()
                                        .items_center()
                                        .gap_1()
                                        .child(
                                            Icon::new(assets::IconName::LoaderCircle)
                                                .xsmall()
                                                .text_color(muted_foreground),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(muted_foreground)
                                                .child(ui_text(&ui_language, "Validating…")),
                                        ),
                                )
                            })
                            .child(
                                Button::new("toggle-follow-cursor")
                                    .icon(assets::IconName::Crosshair)
                                    .label(ui_text(&ui_language, "Follow cursor"))
                                    .ghost()
                                    .small()
                                    .selected(self.follow_cursor)
                                    .aria_selected(self.follow_cursor)
                                    .tooltip(ui_text(
                                        &ui_language,
                                        "Sync preview to the operation or schema under the editor cursor",
                                    ))
                                    .accessibility_label(ui_text(&ui_language, "Follow editor cursor"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.on_toggle_follow_cursor(cx);
                                    })),
                            )
                            .when(can_fetch_graphql_schema, |this| {
                                this.child(
                                    Button::new("fetch-graphql-schema")
                                        .icon(assets::IconName::Server)
                                        .label(ui_text(&ui_language, "Fetch schema"))
                                        .ghost()
                                        .small()
                                        .tooltip(ui_text(
                                            &ui_language,
                                            "Fetch the schema from the GraphQL endpoint with an introspection query",
                                        ))
                                        .accessibility_label(ui_text(
                                            &ui_language,
                                            "Fetch GraphQL schema",
                                        ))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.fetch_graphql_schema(cx);
                                        })),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("preview-spec-version")
                            .text_sm()
                            .text_color(muted_foreground)
                            .when(spec_normalized, |this| {
                                let tip = ui_text(&ui_language, "Normalized for OpenAPI 3.1 inspection");
                                this.tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(tip.clone())
                                        .build(window, cx)
                                })
                            })
                            .child(spec_version),
                    )
                    .when(attached_schema, |this| {
                        this.child(
                            div()
                                .id("preview-attached-schema")
                                .px_1p5()
                                .py_0p5()
                                .rounded_full()
                                .border_1()
                                .border_color(border)
                                .text_xs()
                                .text_color(muted_foreground)
                                .tooltip(move |window, cx| {
                                    let label = if attached_schema_source.is_empty() {
                                        "Schema attached".to_string()
                                    } else {
                                        format!("Schema attached from {attached_schema_source}")
                                    };
                                    gpui_kit::component::tooltip::Tooltip::new(label)
                                        .build(window, cx)
                                })
                                .child(ui_text(&ui_language, "Schema attached")),
                        )
                    }),
            )
            .child(div().w_full().px_4().pt_3().child(preview_nav));
        if let Some(previous_location) = self.preview_nav_history.last().cloned() {
            let back_label = match &previous_location {
                PreviewLocation::Operation { label, .. } => label.clone(),
                PreviewLocation::Schema { name, .. } => name.clone(),
            };
            let trail_items: Vec<String> = self
                .preview_nav_history
                .iter()
                .rev()
                .take(3)
                .rev()
                .map(|loc| match loc {
                    PreviewLocation::Operation { label, .. } => label.clone(),
                    PreviewLocation::Schema { name, .. } => name.clone(),
                })
                .collect();
            preview = preview.child(
                div().w_full().px_4().pt_2().child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .px_2p5()
                        .py_1()
                        .rounded(cx.theme().radius)
                        .border_1()
                        .border_color(border)
                        .bg(cx.theme().muted)
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap_2()
                                .child(
                                    Button::new("preview-nav-back")
                                        .label(format!(
                                            "← {} {}",
                                            ui_text(&ui_language, "Back to"),
                                            back_label
                                        ))
                                        .ghost()
                                        .small()
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.navigate_preview_back(window, cx);
                                        })),
                                )
                                .when(trail_items.len() > 1, |this| {
                                    this.child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_xs()
                                            .text_color(muted_foreground)
                                            .child(trail_items.join(" › ")),
                                    )
                                }),
                        )
                        .child(
                            Button::new("preview-nav-clear")
                                .icon(assets::IconName::X)
                                .ghost()
                                .small()
                                .tooltip(ui_text(&ui_language, "Clear navigation history"))
                                .accessibility_label(ui_text(
                                    &ui_language,
                                    "Clear navigation history",
                                ))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.preview_nav_history.clear();
                                    cx.notify();
                                })),
                        ),
                ),
            );
        }
        let pending_scroll = self.pending_preview_scroll.clone();
        let mut preview_items: Vec<AnyElement> = Vec::new();
        let mut scroll_target_index: Option<usize> = None;
        if self.preview_section == PreviewSection::Endpoints
            && let Some(api_info) = api_info.as_ref()
        {
            let description = if api_info.description.is_empty() {
                ui_text(&self.settings.ui_language, "No API description provided.")
            } else {
                api_info.description.clone()
            };
            let description_is_long =
                description.lines().count() > 5 || description.chars().count() > 300;
            let displayed_description = if description_is_long && !self.expanded_api_description {
                let mut clipped = String::new();
                let mut in_fence = false;
                for (line_idx, line) in description.lines().enumerate() {
                    if line_idx >= 4 || clipped.chars().count() >= 240 {
                        break;
                    }
                    if line.trim_start().starts_with("```") {
                        in_fence = !in_fence;
                    }
                    if !clipped.is_empty() {
                        clipped.push('\n');
                    }
                    clipped.push_str(line);
                }
                if in_fence {
                    clipped.push_str("\n```");
                } else if !clipped.ends_with('…') {
                    clipped.push('…');
                }
                clipped
            } else {
                description.clone()
            };
            preview_items.push(
                v_flex()
                    .flex_none()
                    .w_full()
                    .gap_1()
                    .child(div().w_full().text_sm().child(TextView::markdown(
                        "openapi-info-description",
                        &displayed_description,
                    )))
                    .when(description_is_long, |this| {
                        this.child(
                            h_flex().child(
                                Button::new("toggle-api-description")
                                    .label(ui_text(
                                        &ui_language,
                                        if self.expanded_api_description {
                                            "Show less"
                                        } else {
                                            "Show more"
                                        },
                                    ))
                                    .ghost()
                                    .small()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.expanded_api_description =
                                            !this.expanded_api_description;
                                        cx.notify();
                                    })),
                            ),
                        )
                    })
                    .into_any_element(),
            );
            let metadata_links = [
                (
                    ui_text(&self.settings.ui_language, "External docs"),
                    api_info.external_docs.clone(),
                ),
                (
                    ui_text(&self.settings.ui_language, "Contact"),
                    api_info.contact_url.clone(),
                ),
                (
                    ui_text(&self.settings.ui_language, "License"),
                    api_info.license_url.clone(),
                ),
            ];
            if metadata_links.iter().any(|(_, url)| url.is_some()) {
                preview_items.push(
                    h_flex()
                        .flex_none()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .gap_3()
                        .children(metadata_links.into_iter().filter_map(|(label, url)| {
                            let url = url?;
                            Some(
                                Button::new(format!("api-metadata-{label}"))
                                    .icon(assets::IconName::ExternalLink)
                                    .label(label)
                                    .ghost()
                                    .small()
                                    .on_click(move |_, _, cx| cx.open_url(&url)),
                            )
                        }))
                        .into_any_element(),
                );
            }
            if !api_info.servers.is_empty() || !api_info.security_schemes.is_empty() {
                let mut connection_details = v_flex()
                    .w_full()
                    .gap_2()
                    .rounded(cx.theme().radius_lg)
                    .border_1()
                    .border_color(border)
                    .bg(cx.theme().muted)
                    .p_3()
                    .child({
                        let connection_workspace = cx.entity();
                        clickable_row(
                            "connection-details-header",
                            ui_text(&self.settings.ui_language, "Toggle connection details"),
                            cx.theme(),
                            Some(cx.theme().list_hover),
                            move |_window, cx| {
                                connection_workspace.update(cx, |this, cx| {
                                    this.connection_details_open = !this.connection_details_open;
                                    cx.notify();
                                });
                            },
                        )
                        .w_full()
                        .justify_between()
                        .gap_2()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(section_label_owned(
                                    ui_text(&self.settings.ui_language, "Connection details"),
                                    cx.theme().foreground,
                                ))
                                .child(
                                    div().text_xs().text_color(muted_foreground).child(
                                        ui_text(
                                            &self.settings.ui_language,
                                            "{servers} servers · {schemes} schemes",
                                        )
                                        .replace("{servers}", &api_info.servers.len().to_string())
                                        .replace(
                                            "{schemes}",
                                            &api_info.security_schemes.len().to_string(),
                                        ),
                                    ),
                                ),
                        )
                        .child(
                            Icon::new(if self.connection_details_open {
                                assets::IconName::ChevronUp
                            } else {
                                assets::IconName::ChevronDown
                            })
                            .small()
                            .text_color(muted_foreground),
                        )
                    });
                if self.connection_details_open && !api_info.servers.is_empty() {
                    connection_details = connection_details.child(
                        v_flex()
                            .gap_1()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        Icon::new(assets::IconName::Globe)
                                            .xsmall()
                                            .text_color(muted_foreground),
                                    )
                                    .child(micro_label(
                                        ui_text(&self.settings.ui_language, "Servers"),
                                        muted_foreground,
                                    )),
                            )
                            .children(api_info.server_infos.iter().enumerate().map(
                                |(s_idx, info)| {
                                    h_flex()
                                        .w_full()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .gap_0p5()
                                                .child(
                                                    div()
                                                        .truncate()
                                                        .font_family(mono_font.clone())
                                                        .text_sm()
                                                        .text_color(cx.theme().foreground)
                                                        .child(info.url.clone()),
                                                )
                                                .when(
                                                    !info.description.trim().is_empty(),
                                                    |this| {
                                                        this.child(
                                                            div()
                                                                .truncate()
                                                                .text_xs()
                                                                .text_color(muted_foreground)
                                                                .child(info.description.clone()),
                                                        )
                                                    },
                                                ),
                                        )
                                        .child(
                                            Clipboard::new(format!(
                                                "copy-preview-server-{document_id}-{s_idx}"
                                            ))
                                            .value(info.url.clone()),
                                        )
                                },
                            )),
                    );
                }
                if self.connection_details_open && !api_info.security_schemes.is_empty() {
                    connection_details = connection_details.child(
                        v_flex()
                            .gap_1()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        Icon::new(assets::IconName::Lock)
                                            .xsmall()
                                            .text_color(muted_foreground),
                                    )
                                    .child(micro_label(
                                        ui_text(&self.settings.ui_language, "Security · credentials are never saved"),
                                        muted_foreground,
                                    )),
                            )
                            .children(api_info.security_schemes.iter().map(|scheme| {
                                let oauth = scheme.scheme_type == "oauth2";
                                v_flex()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(muted_foreground)
                                            .child(format!(
                                                "{} · {}{}{}",
                                                scheme.name,
                                                scheme.scheme_type,
                                                if scheme.location.is_empty() { String::new() } else { format!(" · {}", scheme.location) },
                                                if scheme.description.is_empty() { String::new() } else { format!(" · {}", scheme.description) }
                                            )),
                                    )
                                    .when(oauth, |this| {
                                        this.children(scheme.oauth_flows.iter().map(|flow| {
                                            h_flex()
                                                .w_full()
                                                .flex_wrap()
                                                .items_center()
                                                .gap_2()
                                                .child(micro_label(flow.name.clone(), muted_foreground))
                                                .when(!flow.scopes.is_empty(), |this| {
                                                    this.child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(muted_foreground)
                                                            .child(flow.scopes.join(" · ")),
                                                    )
                                                })
                                                .when_some(flow.authorization_url.clone(), |this, url| {
                                                    this.child(
                                                        Button::new(format!("oauth-authorize-{}-{}", scheme.name, flow.name))
                                                            .label(ui_text(&ui_language, "Open authorization URL"))
                                                            .ghost()
                                                            .small()
                                                            .on_click(move |_, _, cx| cx.open_url(&url)),
                                                    )
                                                })
                                                .when_some(flow.token_url.clone(), |this, url| {
                                                    this.child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(muted_foreground)
                                                            .child(url),
                                                    )
                                                })
                                        }))
                                    })
                            }))
                            .when(
                                api_info
                                    .security_schemes
                                    .iter()
                                    .any(|scheme| scheme.scheme_type == "oauth2"),
                                |this| {
                                    this.child(
                                        div()
                                            .text_xs()
                                            .text_color(muted_foreground)
                                            .child(ui_text(
                                                &ui_language,
                                                "OAuth2 access tokens are sent as Bearer tokens: paste one in Try it out · Auth.",
                                            )),
                                    )
                                },
                            )
                            .child({
                                let has_preset = self
                                    .document_auth_presets
                                    .get(&document_id)
                                    .is_some_and(|(mode, _, secret)| {
                                        mode != "none" && !secret.trim().is_empty()
                                    });
                                let doc_auth_workspace = cx.entity();
                                let current_mode = self.auth_mode.clone();
                                let mode_dropdown = Button::new(format!("doc-auth-mode-{document_id}"))
                                    .label(ui_text(&ui_language, auth_mode_label(&current_mode)))
                                    .outline()
                                    .small()
                                    .dropdown_caret(true)
                                    .dropdown_menu_with_anchor(Anchor::BottomLeft, {
                                        let workspace = doc_auth_workspace.clone();
                                        let lang = ui_language.clone();
                                        let active_mode = current_mode.clone();
                                        move |menu, _, _| {
                                            AUTH_MODES.iter().fold(menu, |menu, mode| {
                                                let ws = workspace.clone();
                                                let mode_value = (*mode).to_string();
                                                menu.item(
                                                    PopupMenuItem::new(ui_text(
                                                        &lang,
                                                        auth_mode_label(mode),
                                                    ))
                                                    .checked(active_mode == *mode)
                                                    .on_click(move |_, window, app| {
                                                        ws.update(app, |this, cx| {
                                                            this.auth_mode = mode_value.clone();
                                                            let (cred_ph, name_ph) =
                                                                auth_field_placeholders(&this.auth_mode);
                                                            this.bearer_input.update(cx, |s, cx| {
                                                                s.set_placeholder(cred_ph, window, cx);
                                                            });
                                                            this.auth_name_input.update(cx, |s, cx| {
                                                                s.set_placeholder(name_ph, window, cx);
                                                            });
                                                            cx.notify();
                                                        });
                                                    }),
                                                )
                                            })
                                        }
                                    });
                                v_flex()
                                    .w_full()
                                    .gap_1p5()
                                    .pt_2()
                                    .border_t_1()
                                    .border_color(border)
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .child(micro_label(
                                                ui_text(
                                                    &ui_language,
                                                    "Session credentials · inherited by new request tabs",
                                                ),
                                                muted_foreground,
                                            ))
                                            .when(has_preset, |this| {
                                                this.child(status_chip(
                                                    ui_text(&ui_language, "Active"),
                                                    cx.theme().green,
                                                ))
                                            }),
                                    )
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .flex_wrap()
                                            .items_center()
                                            .gap_1p5()
                                            .child(mode_dropdown)
                                            .when(
                                                matches!(
                                                    auth_mode_value(&current_mode),
                                                    "header" | "query" | "cookie"
                                                ),
                                                |this| {
                                                    this.child(
                                                        div().w(px(130.)).child(
                                                            Input::new(&self.auth_name_input)
                                                                .small()
                                                                .aria_label(ui_text(
                                                                    &ui_language,
                                                                    "API-key name",
                                                                )),
                                                        ),
                                                    )
                                                },
                                            )
                                            .when(auth_mode_value(&current_mode) != "none", |this| {
                                                this.child(
                                                    div().flex_1().min_w(px(150.)).child(
                                                        Input::new(&self.bearer_input)
                                                            .small()
                                                            .aria_label(ui_text(
                                                                &ui_language,
                                                                "Session credential",
                                                            )),
                                                    ),
                                                )
                                            })
                                            .child(
                                                Button::new(format!("doc-auth-save-{document_id}"))
                                                    .label(ui_text(&ui_language, "Apply"))
                                                    .small()
                                                    .primary()
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        let mode = auth_mode_value(&this.auth_mode).to_string();
                                                        let name = this.auth_name_input.read(cx).value().trim().to_string();
                                                        let secret = this.bearer_input.read(cx).value().to_string();
                                                        if mode == "none" || secret.trim().is_empty() {
                                                            this.document_auth_presets.remove(&document_id);
                                                            this.status = ui_text(
                                                                &this.settings.ui_language,
                                                                "Cleared session credentials for this document",
                                                            );
                                                        } else {
                                                            this.document_auth_presets.insert(
                                                                document_id,
                                                                (mode, name, secret),
                                                            );
                                                            this.status = ui_text(
                                                                &this.settings.ui_language,
                                                                "Saved session credentials for new request tabs (memory only)",
                                                            );
                                                        }
                                                        cx.notify();
                                                    })),
                                            )
                                            .when(has_preset, |this| {
                                                this.child(
                                                    Button::new(format!("doc-auth-clear-{document_id}"))
                                                        .label(ui_text(&ui_language, "Clear"))
                                                        .ghost()
                                                        .small()
                                                        .on_click(cx.listener(move |this, _, window, cx| {
                                                            this.document_auth_presets.remove(&document_id);
                                                            this.bearer_input.update(cx, |s, cx| {
                                                                s.set_value(String::new(), window, cx);
                                                            });
                                                            this.status = ui_text(
                                                                &this.settings.ui_language,
                                                                "Cleared session credentials for this document",
                                                            );
                                                            cx.notify();
                                                        })),
                                                )
                                            }),
                                    )
                            }),
                    );
                }
                preview_items.push(connection_details.flex_none().into_any_element());
            }
        }
        if self.preview_section == PreviewSection::Endpoints {
            let method_counts: Vec<(String, usize)> = [
                "GET", "POST", "PUT", "PATCH", "DELETE", "OPTIONS", "HEAD", "TRACE",
            ]
            .iter()
            .filter_map(|method| {
                let count = operations
                    .iter()
                    .filter(|operation| operation.method == *method)
                    .count();
                (count > 0 || method_filter == *method).then(|| (method.to_string(), count))
            })
            .collect();
            let method_chips = h_flex()
                .w_full()
                .flex_wrap()
                .items_center()
                .gap_1()
                .child({
                    let selected = method_filter.is_empty();
                    let chip_workspace = cx.entity();
                    filter_pill(
                        "method-chip-all",
                        ui_text(&self.settings.ui_language, "All"),
                        Some(operations.len()),
                        theme.foreground,
                        selected,
                        &theme,
                        move |_, cx| {
                            chip_workspace.update(cx, |this, cx| {
                                this.method_filter.clear();
                                cx.notify();
                            });
                        },
                    )
                })
                .children(method_counts.iter().map(|(method, count)| {
                    let selected = method_filter == *method;
                    let value = method.clone();
                    let color = method_color(method, &theme);
                    let chip_workspace = cx.entity();
                    filter_pill(
                        format!("method-chip-{method}"),
                        method.clone(),
                        Some(*count),
                        color,
                        selected,
                        &theme,
                        move |_, cx| {
                            chip_workspace.update(cx, |this, cx| {
                                if this.method_filter == value {
                                    this.method_filter.clear();
                                } else {
                                    this.method_filter = value.clone();
                                }
                                cx.notify();
                            });
                        },
                    )
                }));
            let deprecated_filter_button = {
                let deprecated_workspace = cx.entity();
                filter_pill(
                    "deprecated-filter",
                    ui_text(&self.settings.ui_language, "Deprecated only"),
                    None,
                    theme.yellow,
                    deprecated_only,
                    &theme,
                    move |_, cx| {
                        deprecated_workspace.update(cx, |this, cx| {
                            this.deprecated_only = !this.deprecated_only;
                            cx.notify();
                        });
                    },
                )
            };
            preview = preview.child(
                div().w_full().px_4().pt_2().child(
                    v_flex()
                        .gap_1p5()
                        .child(
                            h_flex()
                                .w_full()
                                .flex_wrap()
                                .items_center()
                                .gap_1()
                                .child(
                                    Input::new(&self.operation_filter)
                                        .flex_1()
                                        .min_w(px(140.))
                                        .aria_label(ui_text(
                                            &self.settings.ui_language,
                                            "Search endpoints",
                                        )),
                                )
                                .child(deprecated_filter_button)
                                .when(!filter_value.trim().is_empty(), |this| {
                                    this.child(
                                        Button::new("clear-endpoint-filter")
                                            .label(ui_text(
                                                &self.settings.ui_language,
                                                "Clear search",
                                            ))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.operation_filter.update(cx, |state, cx| {
                                                    state.set_value(String::new(), window, cx);
                                                });
                                                cx.notify();
                                            })),
                                    )
                                }),
                        )
                        .when(!method_counts.is_empty(), |this| this.child(method_chips)),
                ),
            );
            let filtered_count = operations
                .iter()
                .filter(|operation| {
                    (filter.is_empty()
                        || format!(
                            "{} {} {} {} {}",
                            operation.method,
                            operation.path,
                            operation.tag,
                            operation.summary,
                            operation.operation_id
                        )
                        .to_lowercase()
                        .contains(&filter))
                        && (method_filter.is_empty() || operation.method == method_filter)
                        && (!deprecated_only || operation.deprecated)
                })
                .count();
            let mut active_filters = Vec::new();
            if !filter_value.trim().is_empty() {
                active_filters.push(ui_text_with(
                    &self.settings.ui_language,
                    "Search: {query}",
                    &[("{query}", filter_value.trim())],
                ));
            }
            if !method_filter.is_empty() {
                active_filters.push(ui_text_with(
                    &self.settings.ui_language,
                    "Method: {method}",
                    &[("{method}", &method_filter)],
                ));
            }
            if deprecated_only {
                active_filters.push(ui_text(&self.settings.ui_language, "Deprecated only"));
            }
            let has_active_filters = !active_filters.is_empty();
            if has_active_filters {
                preview = preview.child(
                    div().w_full().px_4().pt_1().child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_1()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(muted_foreground)
                                    .child(format!(
                                        "{} · {}",
                                        ui_text_with(
                                            &self.settings.ui_language,
                                            "{shown} of {total} endpoints match",
                                            &[
                                                ("{shown}", &filtered_count.to_string()),
                                                ("{total}", &operations.len().to_string()),
                                            ],
                                        ),
                                        active_filters.join(" · ")
                                    )),
                            )
                            .child(
                                Button::new("clear-all-endpoint-filters")
                                    .label(ui_text(&self.settings.ui_language, "Clear filters"))
                                    .ghost()
                                    .small()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.operation_filter.update(cx, |state, cx| {
                                            state.set_value(String::new(), window, cx);
                                        });
                                        this.method_filter.clear();
                                        this.deprecated_only = false;
                                        this.status = ui_text(
                                            &this.settings.ui_language,
                                            "Endpoint filters cleared",
                                        );
                                        cx.notify();
                                    })),
                            ),
                    ),
                );
            }
            if operations.is_empty() {
                let has_api = api_info.is_some();
                preview_items.push(
                div()
                    .flex_none()
                    .w_full()
                    .child(empty_state(
                        if has_api {
                            assets::IconName::FileCode
                        } else {
                            assets::IconName::Hexagon
                        },
                        ui_text(&self.settings.ui_language, if has_api {
                            "No endpoints documented"
                        } else {
                            "Start exploring an API"
                        }),
                        ui_text(&self.settings.ui_language, if has_api {
                            "This OpenAPI document has no endpoints. Open another document or load the sample to explore operations."
                        } else {
                            "Open an OpenAPI file or URL, or load the sample to see endpoints and schemas."
                        }),
                        vec![
                            Button::new("empty-open-file")
                                .label(ui_text(&self.settings.ui_language, "Open file…"))
                                .on_click(cx.listener(|this, _, window, cx| this.on_open(&OpenDocument, window, cx)))
                                .into_any_element(),
                            Button::new("empty-open-url")
                                .label(ui_text(&self.settings.ui_language, "Open URL…"))
                                .on_click(cx.listener(|this, _, window, cx| this.on_open_url(&OpenUrl, window, cx)))
                                .into_any_element(),
                            Button::new("empty-load-sample")
                                .label(ui_text(&self.settings.ui_language, "Load sample"))
                                .primary()
                                .on_click(cx.listener(|this, _, window, cx| this.on_load_sample(&LoadSample, window, cx)))
                                .into_any_element(),
                        ],
                        cx.theme(),
                    ))
                    .into_any_element(),
            );
            }
            let mut tagged_operations: Vec<(String, Vec<usize>)> = Vec::new();
            for (index, operation) in operations.iter().enumerate() {
                if !filter.is_empty()
                    && !format!(
                        "{} {} {} {} {}",
                        operation.method,
                        operation.path,
                        operation.tag,
                        operation.summary,
                        operation.operation_id
                    )
                    .to_lowercase()
                    .contains(&filter)
                {
                    continue;
                }
                if (!method_filter.is_empty() && operation.method != method_filter)
                    || (deprecated_only && !operation.deprecated)
                {
                    continue;
                }
                if let Some((_, indices)) = tagged_operations
                    .iter_mut()
                    .find(|(tag, _)| tag == &operation.tag)
                {
                    indices.push(index);
                } else {
                    tagged_operations.push((operation.tag.clone(), vec![index]));
                }
            }
            if !operations.is_empty() && tagged_operations.is_empty() {
                preview_items.push(
                    div()
                        .flex_none()
                        .w_full()
                        .child(empty_state(
                            assets::IconName::Search,
                            ui_text(
                                &self.settings.ui_language,
                                "No endpoints match these filters",
                            ),
                            ui_text(
                                &self.settings.ui_language,
                                "Try a broader search or method to see more endpoints.",
                            ),
                            vec![
                                Button::new("clear-filters-empty")
                                    .label(ui_text(&self.settings.ui_language, "Clear filters"))
                                    .outline()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.operation_filter.update(cx, |state, cx| {
                                            state.set_value(String::new(), window, cx);
                                        });
                                        this.method_filter.clear();
                                        this.deprecated_only = false;
                                        this.status = ui_text(
                                            &this.settings.ui_language,
                                            "Endpoint filters cleared",
                                        );
                                        cx.notify();
                                    }))
                                    .into_any_element(),
                            ],
                            cx.theme(),
                        ))
                        .into_any_element(),
                );
            }
            for (tag, indices) in tagged_operations {
                let collapsed = collapsed_tags.contains(&tag);
                let description = api_info
                    .as_ref()
                    .and_then(|info| info.tags.iter().find(|tag_info| tag_info.name == tag))
                    .map(|tag_info| tag_info.description.clone())
                    .unwrap_or_default();
                let tag_external_docs = api_info
                    .as_ref()
                    .and_then(|info| info.tags.iter().find(|tag_info| tag_info.name == tag))
                    .and_then(|tag_info| tag_info.external_docs.clone());
                let has_description = !description.is_empty();
                let tag_workspace = cx.entity();
                let activation_tag = tag.clone();
                let header = h_flex()
                    .w_full()
                    .items_center()
                    .gap_1()
                    .child(
                        clickable_row(
                            format!("tag-header-{document_id}-{tag}"),
                            ui_text(&self.settings.ui_language, "Toggle tag"),
                            cx.theme(),
                            Some(cx.theme().list_hover),
                            move |_window, cx| {
                                tag_workspace.update(cx, |this, cx| {
                                    this.toggle_tag(document_id, &activation_tag, cx);
                                });
                            },
                        )
                        .flex_1()
                        .min_w_0()
                        .gap_2()
                        .py_1()
                        .child(
                            Icon::new(if collapsed {
                                assets::IconName::ChevronRight
                            } else {
                                assets::IconName::ChevronDown
                            })
                            .small()
                            .text_color(muted_foreground),
                        )
                        .child(section_label_owned(tag.clone(), cx.theme().foreground))
                        .when(has_description, |this| {
                            this.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .text_color(muted_foreground)
                                    .child(description),
                            )
                        })
                        .when(!has_description, |this| this.child(div().flex_1())),
                    )
                    .when_some(tag_external_docs, |this, url| {
                        this.child(
                            Button::new(format!("tag-ext-docs-{document_id}-{tag}"))
                                .icon(assets::IconName::ExternalLink)
                                .label(ui_text(&ui_language, "Docs"))
                                .ghost()
                                .xsmall()
                                .tooltip(url.clone())
                                .on_click(move |_, _, cx| cx.open_url(&url)),
                        )
                    });
                preview_items.push(
                    div()
                        .flex_none()
                        .w_full()
                        .pt_2()
                        .child(header)
                        .into_any_element(),
                );
                if !collapsed {
                    for index in indices {
                        if let Some(operation) = operations.get(index) {
                            if pending_scroll == Some(PreviewScrollTarget::Operation(index)) {
                                scroll_target_index = Some(preview_items.len());
                            }
                            preview_items.push(self.render_operation_card(
                                document_id,
                                index,
                                operation,
                                api_info.as_ref(),
                                cx,
                            ));
                        }
                    }
                }
            }
        }
        if self.preview_section == PreviewSection::Schemas {
            let (schema_items, schema_target) =
                self.render_schemas_section(pending_scroll.as_ref(), cx);
            let offset = preview_items.len();
            if let Some(rel_ix) = schema_target {
                scroll_target_index = Some(offset + rel_ix);
            }
            preview_items.extend(schema_items);
        }
        if self.preview_section == PreviewSection::History {
            preview_items.push(
                div()
                    .flex_none()
                    .w_full()
                    .child(self.render_history_section(cx))
                    .into_any_element(),
            );
        }

        if let Some(target_ix) = scroll_target_index {
            self.preview_scroll_handle.scroll_to_top_of_item(target_ix);
            if self.pending_preview_scroll_passes > 1 {
                self.pending_preview_scroll_passes -= 1;
                cx.notify();
            } else {
                self.pending_preview_scroll = None;
                self.pending_preview_scroll_passes = 0;
            }
        } else if self.pending_preview_scroll.is_some() {
            self.pending_preview_scroll = None;
            self.pending_preview_scroll_passes = 0;
        }

        preview = preview.child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("preview-body-scroll")
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .p_4()
                        .overflow_y_scroll()
                        .track_scroll(&self.preview_scroll_handle)
                        .children(preview_items),
                )
                .vertical_scrollbar(&self.preview_scroll_handle),
        );
        preview.into_any_element()
    }
}
