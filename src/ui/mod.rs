//! Shared UI builders used across the workspace views.

use std::{
    collections::HashSet,
    sync::{Arc, LazyLock},
};

use gpui_kit::{
    component::{
        Icon, Sizable as _, clipboard::Clipboard, h_flex, scroll::ScrollableElement as _,
        theme::Theme, v_flex,
    },
    prelude::FluentBuilder as _,
    *,
};

use crate::{
    api::{self, Operation},
    design::{chrome, opacity, space, text as type_scale},
    i18n::ui_text,
    response::ParsedResponse,
};

/// Longest response body shown before the "show full response" toggle.
pub(crate) const RESPONSE_BODY_PREVIEW_CHAR_LIMIT: usize = 3000;

/// Embedded 256×256 Apiary application logo, decoded once and reused across views.
pub(crate) fn app_logo_image() -> Arc<Image> {
    static LOGO: LazyLock<Arc<Image>> = LazyLock::new(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Png,
            include_bytes!("../../build/icons/app_256.png").to_vec(),
        ))
    });
    Arc::clone(&LOGO)
}
/// Pill-shaped tab used by the document strip. The active tab lifts onto the
/// editor surface with an accent-tinted hairline border; inactive tabs stay
/// quiet until hovered, so the strip reads as one row instead of a patchwork
/// of borders. Colors come from the theme's tab tokens so presets style the
/// strip instead of only its background.
pub(crate) fn tab_shell(active: bool, theme: &Theme) -> Div {
    let accent_border = if theme.background.l > 0.5 {
        opacity::ACCENT_BORDER_LIGHT
    } else {
        opacity::ACCENT_BORDER
    };
    h_flex()
        .h(px(chrome::TAB))
        .items_center()
        .gap_1()
        .px_2()
        .rounded(theme.radius)
        .border_1()
        .when(active, |this| {
            this.border_color(theme.blue.opacity(accent_border))
                .bg(theme.tab_active)
                .text_color(theme.tab_active_foreground)
                .shadow_2xs()
        })
        .when(!active, |this| {
            this.border_color(transparent_black())
                .bg(transparent_black())
                .text_color(theme.tab_foreground)
                .hover(|this| {
                    this.bg(theme.list_hover)
                        .border_color(theme.border.opacity(opacity::BORDER_SUBTLE))
                })
        })
}

/// Label color for a tab, matching the theme tokens used by [`tab_shell`].
/// Buttons set their own text color, so tab buttons apply this explicitly
/// instead of inheriting it from the shell.
pub(crate) fn tab_label_color(active: bool, theme: &Theme) -> Hsla {
    if active {
        theme.tab_active_foreground
    } else {
        theme.tab_foreground
    }
}

pub(crate) fn panel_card(theme: &Theme) -> Div {
    v_flex()
        .rounded(theme.radius_lg)
        .border_1()
        .border_color(theme.border)
        .bg(theme.muted)
}

/// Centered zero-state card for a pane section: icon, short title and one line
/// of guidance, matching the preview's empty-state language.
pub(crate) fn pane_hint(
    icon: assets::IconName,
    title: String,
    hint: String,
    theme: &Theme,
) -> AnyElement {
    v_flex()
        .w_full()
        .items_center()
        .gap_1()
        .px_4()
        .py_4()
        .rounded(theme.radius_lg)
        .border_1()
        .border_dashed()
        .border_color(theme.border)
        .bg(theme.muted.opacity(0.4))
        .child(
            div()
                .flex_none()
                .p_1()
                .rounded_full()
                .border_1()
                .border_color(theme.border)
                .bg(theme.background)
                .child(Icon::new(icon).small().text_color(theme.blue)),
        )
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(
            div()
                .max_w(px(340.))
                .text_center()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(hint),
        )
        .into_any_element()
}

/// Slim inline zero-state for a subsection inside a pane.
pub(crate) fn pane_hint_row(icon: assets::IconName, text: String, theme: &Theme) -> AnyElement {
    h_flex()
        .w_full()
        .items_center()
        .gap_2()
        .px_2()
        .py_2()
        .rounded(theme.radius)
        .border_1()
        .border_dashed()
        .border_color(theme.border)
        .text_xs()
        .text_color(theme.muted_foreground)
        .child(Icon::new(icon).flex_none().xsmall())
        .child(text)
        .into_any_element()
}

/// Shared zero-state block: icon, title, one-line explanation and an optional
/// action row. Preview sections and panels use it so every "nothing here"
/// state reads the same.
pub(crate) fn empty_state(
    icon: assets::IconName,
    title: String,
    description: String,
    actions: Vec<AnyElement>,
    theme: &Theme,
) -> AnyElement {
    let mut block = v_flex()
        .w_full()
        .items_center()
        .justify_center()
        .gap_2()
        .px_4()
        .py_6()
        .rounded(theme.radius_lg)
        .border_1()
        .border_dashed()
        .border_color(theme.border)
        .bg(theme.muted)
        .child(
            div()
                .flex_none()
                .p_2()
                .rounded_full()
                .border_1()
                .border_color(theme.border)
                .bg(theme.background)
                .child(Icon::new(icon).small().text_color(theme.blue)),
        )
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(
            div()
                .max_w(px(420.))
                .text_center()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(description),
        );
    if !actions.is_empty() {
        block = block.child(h_flex().items_center().gap_2().children(actions));
    }
    block.into_any_element()
}

pub(crate) fn settings_section_header(theme: &Theme, title: String, description: String) -> Div {
    v_flex()
        .w_full()
        .gap_1()
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(description),
        )
}

pub(crate) fn settings_row(
    theme: &Theme,
    title: String,
    description: Option<String>,
    control: impl IntoElement,
) -> Div {
    let mut label = v_flex().flex_1().min_w_0().gap_0p5().child(
        div()
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .child(title),
    );
    if let Some(description) = description {
        label = label.child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(description),
        );
    }
    h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap_4()
        .child(label)
        .child(div().flex_none().child(control))
}

pub(crate) fn method_color(method: &str, theme: &Theme) -> Hsla {
    match method {
        "GET" => theme.blue,
        "POST" => theme.green,
        "PUT" => theme.yellow,
        "PATCH" => theme.cyan,
        "DELETE" => theme.red,
        "HEAD" => theme.magenta,
        "GRPC" => theme.magenta,
        _ => theme.muted_foreground,
    }
}

pub(crate) fn status_color(status: &str, theme: &Theme) -> Hsla {
    // gRPC status codes are not HTTP codes: 0 is OK, and the remaining codes
    // don't share HTTP's first-digit meaning.
    if let Some(code) = status.strip_prefix("GRPC ") {
        return match code
            .split_whitespace()
            .next()
            .and_then(|code| code.parse::<i32>().ok())
        {
            Some(0) => theme.green,
            // Canceled, DeadlineExceeded.
            Some(1 | 4) => theme.yellow,
            Some(_) => theme.red,
            None => theme.muted_foreground,
        };
    }
    match status.chars().next() {
        Some('1') => theme.muted_foreground,
        Some('2') => theme.green,
        Some('3') => theme.blue,
        Some('4') => theme.yellow,
        Some('5') => theme.red,
        _ => theme.muted_foreground,
    }
}

/// Shared tinted pill behind method badges, status chips and the required
/// marker, so their padding, type scale and fill never drift apart.
pub(crate) fn tinted_pill(label: impl Into<String>, color: Hsla, radius: Option<Pixels>) -> Div {
    div()
        .flex_none()
        .px_1p5()
        .py_0p5()
        .when_some(radius, |this, radius| this.rounded(radius))
        .when(radius.is_none(), |this| this.rounded_full())
        .bg(color.opacity(opacity::BADGE_FILL))
        .text_color(color)
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .child(label.into())
}

/// Tabular figures for counts, timings and sizes, so numbers keep a fixed
/// width while values update and columns line up across rows.
pub(crate) fn tabular_numbers() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".to_string(), 1)]))
}

pub(crate) fn method_badge(method: &str, theme: &Theme) -> Div {
    tinted_pill(method, method_color(method, theme), Some(theme.radius))
        .flex()
        .justify_center()
        .font_family(theme.mono_font_family.clone())
        .font_features(tabular_numbers())
}

pub(crate) fn status_chip(label: String, color: Hsla) -> Div {
    tinted_pill(label, color, None)
}

/// Status chip + metric pills (duration, size, …) for a parsed response.
/// `large` matches the roomier padding used in the request-tab header.
pub(crate) fn response_status_chips(
    parsed: &ParsedResponse,
    theme: &Theme,
    metric_bg: Hsla,
    large: bool,
) -> AnyElement {
    let mut row = h_flex().flex_none().items_center().gap_1p5();
    if parsed.status.is_empty() {
        return row.into_any_element();
    }
    let color = parsed
        .status_code()
        .map(|code| status_color(code, theme))
        .unwrap_or(theme.muted_foreground);
    row = row.child(
        status_chip(parsed.status.clone(), color)
            .flex_none()
            .when(large, |this| this.px_2().py_0p5()),
    );
    for (idx, metric) in parsed.metrics.iter().enumerate() {
        let (display, exact_tooltip) = crate::response::format_response_metric(metric);
        row = row.child(
            div()
                .id(SharedString::from(format!(
                    "response-metric-{idx}-{display}"
                )))
                .flex_none()
                .when(large, |this| this.px_1p5().py_0p5())
                .when(!large, |this| this.px_1p5().py_0p5())
                .rounded_full()
                .bg(metric_bg)
                .text_xs()
                .font_features(tabular_numbers())
                .text_color(theme.muted_foreground)
                .when_some(exact_tooltip, |this, tip| {
                    this.tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                    })
                })
                .child(display),
        );
    }
    row.into_any_element()
}

/// "Copy response" (full raw result) and, when `body_id` is given,
/// "Copy response body" buttons.
pub(crate) fn response_copy_buttons(
    full_id: &str,
    result_text: &str,
    body_id: Option<&str>,
    body: &str,
    ui_language: &str,
) -> AnyElement {
    let mut row = h_flex().items_center().gap_1();
    row = row.child(
        Clipboard::new(full_id.to_string())
            .label(ui_text(ui_language, "Copy response"))
            .value(result_text.to_string()),
    );
    if let Some(body_id) = body_id {
        row = row.child(
            Clipboard::new(body_id.to_string())
                .label(ui_text(ui_language, "Copy response body"))
                .value(body.to_string()),
        );
    }
    row.into_any_element()
}

pub(crate) fn required_badge(theme: &Theme, ui_language: &str) -> AnyElement {
    tinted_pill(ui_text(ui_language, "required"), theme.red, None).into_any_element()
}

pub(crate) fn section_label_owned(label: String, color: Hsla) -> AnyElement {
    div()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .child(label)
        .into_any_element()
}

/// Page-level title token (20px bold), used for the API title in the preview.
pub(crate) fn page_title(text: String) -> Div {
    div()
        .text_size(px(type_scale::PAGE))
        .font_weight(FontWeight::BOLD)
        .child(text)
}

/// Uppercase micro-label token (11px semibold), used for small caps group
/// headers inside cards (Servers, Security, Response body, …).
pub(crate) fn micro_label(label: impl Into<String>, color: Hsla) -> AnyElement {
    div()
        .text_size(px(type_scale::MICRO))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .child(label.into().to_uppercase())
        .into_any_element()
}

pub(crate) fn request_body_media_types(operation: &Operation) -> Vec<String> {
    operation
        .request_body
        .as_ref()
        .and_then(|request_body| request_body.get("content"))
        .and_then(serde_json::Value::as_object)
        .map(|content| content.keys().cloned().collect())
        .unwrap_or_default()
}

pub(crate) fn selected_request_content_type(operation: &Operation, selected: &str) -> String {
    let media_types = request_body_media_types(operation);
    media_types
        .iter()
        .find(|media_type| media_type.as_str() == selected.trim())
        .cloned()
        .or_else(|| {
            media_types
                .iter()
                .find(|media_type| media_type.as_str() == "application/json")
                .cloned()
        })
        .or_else(|| media_types.first().cloned())
        .unwrap_or_else(|| "application/json".to_string())
}

/// Unified code block: optional header bar with a language label and copy
/// button, syntax highlighting detected from `media_type` (or the content
/// itself when empty), rendered on `surface`.
pub(crate) fn styled_code_block(
    code: String,
    theme: &Theme,
    media_type: &str,
    surface: Hsla,
    header: Option<(&str, String, String)>,
) -> AnyElement {
    let highlights = match example_language(media_type, &code) {
        ExampleLanguage::Json => json_example_highlights(&code, theme),
        ExampleLanguage::Xml => xml_example_highlights(&code, theme),
        ExampleLanguage::Form => form_example_highlights(&code, theme),
        ExampleLanguage::Text => Vec::new(),
    };
    let mut block = v_flex()
        .w_full()
        .rounded(theme.radius)
        .border_1()
        .border_color(theme.border)
        .bg(surface)
        .overflow_hidden();
    if let Some((label, copy_id, copy_label)) = header {
        block = block.child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_2()
                .px_2()
                .py_1()
                .border_b_1()
                .border_color(theme.border)
                .child(micro_label(label, theme.muted_foreground))
                .child(
                    Clipboard::new(copy_id)
                        .label(copy_label)
                        .value(code.clone()),
                ),
        );
    }
    block
        .child(
            div()
                .w_full()
                .p_2()
                .overflow_x_scrollbar()
                .whitespace_nowrap()
                .font_family(theme.mono_font_family.clone())
                .text_sm()
                .child(StyledText::new(code).with_highlights(highlights)),
        )
        .into_any_element()
}

pub(crate) fn code_block(code: String, theme: &Theme) -> AnyElement {
    styled_code_block(code, theme, "text", theme.muted, None)
}

pub(crate) fn response_body_preview(body: &str, expanded: bool) -> String {
    if expanded {
        return body.to_string();
    }

    let mut chars = body.chars();
    let mut preview = chars
        .by_ref()
        .take(RESPONSE_BODY_PREVIEW_CHAR_LIMIT)
        .collect::<String>();
    if chars.next().is_some() {
        preview.push_str("\n\n… response body collapsed …");
    }
    preview
}

pub(crate) fn response_code_block(code: String, theme: &Theme) -> AnyElement {
    // No header (callers label the section and offer copy separately), but
    // JSON/XML/form bodies now get the same highlighting as examples.
    styled_code_block(code, theme, "", theme.background, None)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExampleLanguage {
    Json,
    Xml,
    Form,
    Text,
}

pub(crate) fn example_language(media_type: &str, code: &str) -> ExampleLanguage {
    let media_type = media_type.to_ascii_lowercase();
    let trimmed = code.trim_start();
    if media_type.contains("json") {
        ExampleLanguage::Json
    } else if media_type.contains("xml") {
        ExampleLanguage::Xml
    } else if media_type.contains("x-www-form-urlencoded") {
        ExampleLanguage::Form
    } else if trimmed.starts_with('{') || trimmed.starts_with('[') {
        ExampleLanguage::Json
    } else if trimmed.starts_with('<') {
        ExampleLanguage::Xml
    } else {
        ExampleLanguage::Text
    }
}

pub(crate) fn example_code_block(
    code: String,
    media_type: &str,
    theme: &Theme,
    copy_id: String,
    ui_language: &str,
) -> AnyElement {
    let label = match example_language(media_type, &code) {
        ExampleLanguage::Json => "JSON",
        ExampleLanguage::Xml => "XML",
        ExampleLanguage::Form => "Form",
        ExampleLanguage::Text => "Text",
    };
    styled_code_block(
        code,
        theme,
        media_type,
        theme.muted,
        Some((label, copy_id, ui_text(ui_language, "Copy"))),
    )
}

pub(crate) fn push_example_span(
    spans: &mut Vec<(std::ops::Range<usize>, HighlightStyle)>,
    code: &str,
    start: usize,
    end: usize,
    color: Hsla,
) {
    if start < end
        && end <= code.len()
        && code.is_char_boundary(start)
        && code.is_char_boundary(end)
    {
        spans.push((
            start..end,
            HighlightStyle {
                color: Some(color),
                ..Default::default()
            },
        ));
    }
}

pub(crate) fn json_example_highlights(
    code: &str,
    theme: &Theme,
) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    let mut spans = Vec::new();
    let bytes = code.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'"' => {
                let start = index;
                index += 1;
                while index < bytes.len() {
                    match bytes[index] {
                        b'\\' => index += 2,
                        b'"' => {
                            index += 1;
                            break;
                        }
                        _ => index += 1,
                    }
                }
                let mut probe = index;
                while probe < bytes.len() && bytes[probe].is_ascii_whitespace() {
                    probe += 1;
                }
                let color = if probe < bytes.len() && bytes[probe] == b':' {
                    theme.blue
                } else {
                    theme.green
                };
                push_example_span(&mut spans, code, start, index.min(bytes.len()), color);
            }
            b'-' | b'0'..=b'9' => {
                let start = index;
                index += 1;
                while index < bytes.len()
                    && (bytes[index].is_ascii_digit()
                        || matches!(bytes[index], b'.' | b'e' | b'E' | b'+' | b'-'))
                {
                    index += 1;
                }
                push_example_span(&mut spans, code, start, index, theme.yellow);
            }
            b't' | b'f' | b'n' => {
                let start = index;
                while index < bytes.len() && bytes[index].is_ascii_alphabetic() {
                    index += 1;
                }
                let color = match &code[start..index] {
                    "true" | "false" => theme.magenta,
                    "null" => theme.red,
                    _ => theme.foreground,
                };
                push_example_span(&mut spans, code, start, index, color);
            }
            _ => index += 1,
        }
    }
    spans
}

pub(crate) fn xml_example_highlights(
    code: &str,
    theme: &Theme,
) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    let mut spans = Vec::new();
    let bytes = code.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'<' {
            index += 1;
            continue;
        }
        if code[index..].starts_with("<!--") {
            let end = code[index..]
                .find("-->")
                .map(|offset| index + offset + 3)
                .unwrap_or(bytes.len());
            push_example_span(&mut spans, code, index, end, theme.muted_foreground);
            index = end;
            continue;
        }
        if code[index..].starts_with("<![CDATA[") {
            let end = code[index..]
                .find("]]>")
                .map(|offset| index + offset + 3)
                .unwrap_or(bytes.len());
            push_example_span(&mut spans, code, index, end, theme.muted_foreground);
            index = end;
            continue;
        }
        index += 1;
        if index < bytes.len() && bytes[index] == b'/' {
            index += 1;
        }
        if index < bytes.len() && (bytes[index] == b'?' || bytes[index] == b'!') {
            index += 1;
        }
        let name_start = index;
        while index < bytes.len() && is_xml_name_byte(bytes[index]) {
            index += 1;
        }
        push_example_span(&mut spans, code, name_start, index, theme.blue);
        loop {
            while index < bytes.len() && bytes[index].is_ascii_whitespace() {
                index += 1;
            }
            if index >= bytes.len() {
                break;
            }
            match bytes[index] {
                b'>' => {
                    push_example_span(&mut spans, code, index, index + 1, theme.muted_foreground);
                    index += 1;
                    break;
                }
                b'/' => {
                    let end = (index + 2).min(bytes.len());
                    push_example_span(&mut spans, code, index, end, theme.muted_foreground);
                    index = end;
                    break;
                }
                b'?' | b'=' => {
                    push_example_span(&mut spans, code, index, index + 1, theme.muted_foreground);
                    index += 1;
                }
                b'"' | b'\'' => {
                    let quote = bytes[index];
                    let start = index;
                    index += 1;
                    while index < bytes.len() && bytes[index] != quote {
                        index += 1;
                    }
                    index = (index + 1).min(bytes.len());
                    push_example_span(&mut spans, code, start, index, theme.green);
                }
                _ => {
                    let start = index;
                    while index < bytes.len() && is_xml_name_byte(bytes[index]) {
                        index += 1;
                    }
                    if index == start {
                        index += 1;
                    } else {
                        push_example_span(&mut spans, code, start, index, theme.cyan);
                    }
                }
            }
        }
    }
    spans
}

pub(crate) fn is_xml_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'-' | b'.')
}

pub(crate) fn form_example_highlights(
    code: &str,
    theme: &Theme,
) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    let mut spans = Vec::new();
    let mut offset = 0;
    for pair in code.split('&') {
        match pair.find('=') {
            Some(equals) => {
                push_example_span(&mut spans, code, offset, offset + equals, theme.blue);
                push_example_span(
                    &mut spans,
                    code,
                    offset + equals,
                    offset + equals + 1,
                    theme.muted_foreground,
                );
                push_example_span(
                    &mut spans,
                    code,
                    offset + equals + 1,
                    offset + pair.len(),
                    theme.green,
                );
            }
            None if !pair.is_empty() => {
                push_example_span(&mut spans, code, offset, offset + pair.len(), theme.green);
            }
            None => {}
        }
        offset += pair.len() + 1;
    }
    spans
}

/// True when the tree line at `index` has children (the next line is deeper).
pub(crate) fn schema_node_has_children(lines: &[String], index: usize) -> bool {
    let depth = |line: &String| {
        line.chars()
            .take_while(|character| *character == ' ')
            .count()
            / 2
    };
    lines
        .get(index + 1)
        .is_some_and(|next| depth(next) > depth(&lines[index]))
}

pub(crate) fn visible_schema_tree_lines(
    schema_name: &str,
    lines: &[String],
    collapsed_nodes: &HashSet<String>,
) -> Vec<(usize, String, bool, bool)> {
    let mut visible = Vec::new();
    let mut collapsed_depths = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let depth = line
            .chars()
            .take_while(|character| *character == ' ')
            .count()
            / 2;
        while collapsed_depths
            .last()
            .is_some_and(|hidden_depth| depth <= *hidden_depth)
        {
            collapsed_depths.pop();
        }
        if !collapsed_depths.is_empty() {
            continue;
        }
        let has_children = lines.get(index + 1).is_some_and(|next| {
            next.chars()
                .take_while(|character| *character == ' ')
                .count()
                / 2
                > depth
        });
        let node_key = format!("{schema_name}:{index}");
        let is_collapsed = has_children && collapsed_nodes.contains(&node_key);
        visible.push((index, line.clone(), has_children, is_collapsed));
        if is_collapsed {
            collapsed_depths.push(depth);
        }
    }
    visible
}

pub(crate) fn schema_line_depth(line: &str) -> usize {
    line.chars()
        .take_while(|character| *character == ' ')
        .count()
        / 2
}

pub(crate) fn schema_code_line_content(line: String, theme: &Theme) -> AnyElement {
    let trimmed = line.trim_start();
    let mut spans: Vec<(String, Hsla)> = Vec::new();
    if let Some(reference) = trimmed.strip_prefix("→ ") {
        spans.push(("→ ".to_string(), theme.muted_foreground));
        spans.push((reference.to_string(), theme.blue));
    } else if trimmed.starts_with("(cycle omitted)") || trimmed.starts_with("(depth limit)") {
        spans.push((trimmed.to_string(), theme.muted_foreground));
    } else if let Some((name, details)) = trimmed.split_once(": ") {
        if let Some(name) = name.strip_suffix(" *") {
            spans.push((name.to_string(), theme.blue));
            spans.push((" *".to_string(), theme.red));
        } else {
            spans.push((name.to_string(), theme.blue));
        }
        spans.push((": ".to_string(), theme.muted_foreground));
        spans.extend(highlight_schema_details(details, theme));
    } else {
        spans.push((trimmed.to_string(), theme.foreground));
    }
    h_flex()
        .items_center()
        .font_family(theme.mono_font_family.clone())
        .text_sm()
        .whitespace_nowrap()
        .children(spans.into_iter().map(|(text, color)| {
            div()
                .font_family(theme.mono_font_family.clone())
                .text_sm()
                .whitespace_nowrap()
                .text_color(color)
                .child(text)
        }))
        .into_any_element()
}

pub(crate) fn schema_code_line(line: String, theme: &Theme) -> AnyElement {
    let depth = schema_line_depth(&line);
    let mut row = h_flex()
        .w_full()
        .items_stretch()
        .font_family(theme.mono_font_family.clone())
        .text_sm()
        .whitespace_nowrap();
    // Indent guides: one hairline per ancestor level, replacing raw spaces so
    // they stay aligned regardless of the mono font's exact character width.
    for _ in 0..depth {
        row = row.child(
            div()
                .flex_none()
                .w(px(space::MD))
                .border_l_1()
                .border_color(theme.border.opacity(opacity::BORDER_SUBTLE)),
        );
    }
    row.child(schema_code_line_content(line, theme))
        .into_any_element()
}

pub(crate) fn highlight_schema_details(details: &str, theme: &Theme) -> Vec<(String, Hsla)> {
    let mut spans = Vec::new();
    let mut rest = details;
    let type_end = rest
        .find(|character: char| character.is_whitespace())
        .unwrap_or(rest.len());
    if type_end > 0 {
        spans.push((rest[..type_end].to_string(), theme.cyan));
        rest = &rest[type_end..];
    }
    while !rest.is_empty() {
        if let Some(stripped) = rest.strip_prefix(" (")
            && let Some(end) = stripped.find(')')
        {
            spans.push((" (".to_string(), theme.muted_foreground));
            spans.push((stripped[..end].to_string(), theme.yellow));
            spans.push((")".to_string(), theme.muted_foreground));
            rest = &stripped[end + 1..];
            continue;
        }
        if let Some(stripped) = rest.strip_prefix(" enum [")
            && let Some(end) = stripped.find(']')
        {
            spans.push((" enum [".to_string(), theme.muted_foreground));
            for (index, value) in stripped[..end].split(", ").enumerate() {
                if index > 0 {
                    spans.push((", ".to_string(), theme.muted_foreground));
                }
                spans.push((value.to_string(), theme.yellow));
            }
            spans.push(("]".to_string(), theme.muted_foreground));
            rest = &stripped[end + 1..];
            continue;
        }
        if let Some(stripped) = rest.strip_prefix(" default ") {
            spans.push((" default ".to_string(), theme.muted_foreground));
            spans.push((stripped.to_string(), theme.magenta));
            rest = "";
            continue;
        }
        spans.push((rest.to_string(), theme.muted_foreground));
        rest = "";
    }
    spans
}

pub(crate) fn parameter_row(
    parameter: &api::Parameter,
    ui_language: &str,
    theme: &Theme,
) -> AnyElement {
    let mut column = v_flex()
        .w_full()
        .gap_1()
        .py_2()
        .border_b_1()
        .border_color(theme.border)
        .child(
            h_flex()
                .w_full()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .font_family(theme.mono_font_family.clone())
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(parameter.name.clone()),
                )
                .child(
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded_full()
                        .border_1()
                        .border_color(theme.border)
                        .font_family(theme.mono_font_family.clone())
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(parameter.location.clone()),
                )
                .when(parameter.required, |this| {
                    this.child(required_badge(theme, ui_language))
                })
                .child(tinted_pill(
                    parameter
                        .schema
                        .get("type")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("any"),
                    theme.cyan,
                    None,
                ))
                .when_some(
                    parameter
                        .schema
                        .get("format")
                        .and_then(serde_json::Value::as_str),
                    |this, fmt| this.child(tinted_pill(fmt, theme.blue, None)),
                )
                .when_some(
                    parameter
                        .schema
                        .get("$ref")
                        .and_then(serde_json::Value::as_str)
                        .and_then(|r| r.rsplit('/').next()),
                    |this, ref_name| {
                        this.child(tinted_pill(&format!("→ {ref_name}"), theme.magenta, None))
                    },
                )
                .when_some(parameter.schema.get("default"), |this, default_val| {
                    let formatted = format!("default: {default_val}");
                    this.child(tinted_pill(&formatted, theme.muted_foreground, None))
                })
                .when_some(
                    parameter
                        .schema
                        .get("enum")
                        .and_then(serde_json::Value::as_array)
                        .filter(|items| !items.is_empty()),
                    |this, items| {
                        let preview = items
                            .iter()
                            .take(6)
                            .map(|item| {
                                item.as_str()
                                    .map(str::to_string)
                                    .unwrap_or_else(|| item.to_string())
                            })
                            .collect::<Vec<_>>()
                            .join(" | ");
                        let suffix = if items.len() > 6 { " …" } else { "" };
                        let label = format!("enum: {preview}{suffix}");
                        this.child(tinted_pill(&label, theme.yellow, None))
                    },
                ),
        );
    if !parameter.description.is_empty() {
        column = column.child(
            div()
                .w_full()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(parameter.description.clone()),
        );
    }
    if let Some(example) = parameter.example.as_ref() {
        column = column.child(
            div()
                .w_full()
                .font_family(theme.mono_font_family.clone())
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(format!(
                    "{} · {}",
                    ui_text(ui_language, "Example"),
                    serde_json::to_string(example).unwrap_or_else(|_| example.to_string())
                )),
        );
    }
    column.into_any_element()
}
