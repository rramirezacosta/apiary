//! Try-it-out request tabs: building, sending, cancelling and history.

use super::*;

impl Workspace {
    pub(super) fn build_request_tab(
        &mut self,
        tab_id: u64,
        document_id: u64,
        document_position: usize,
        index: usize,
        operation: &Operation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> RequestTab {
        let mut subscriptions = Vec::new();
        let server_placeholder = ui_text(&self.settings.ui_language, "Server URL override");
        let server_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(server_placeholder)
        });
        observe_request_input(&server_input, cx, &mut subscriptions);

        let mut params = Vec::new();
        for parameter in &operation.parameters {
            let seed = parameter_seed_value(parameter);
            let placeholder = parameter
                .schema
                .get("type")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("any")
                .to_string();
            let value_input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder.clone())
                    .default_value(seed.clone())
            });
            observe_request_input(&value_input, cx, &mut subscriptions);
            params.push(RequestParamRow {
                location: parameter.location.clone(),
                name: parameter.name.clone(),
                name_input: None,
                value_input,
                enabled: true,
                custom: false,
            });
        }

        let header_name_placeholder = ui_text(&self.settings.ui_language, "Header name");
        let header_value_placeholder = ui_text(&self.settings.ui_language, "Header value");
        let header_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(header_name_placeholder));
        observe_request_input(&header_name_input, cx, &mut subscriptions);
        let header_value_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(header_value_placeholder));
        observe_request_input(&header_value_input, cx, &mut subscriptions);
        let headers = vec![RequestHeaderRow {
            name_input: header_name_input,
            value_input: header_value_input,
            enabled: true,
        }];

        let schemas = self.documents[document_position]
            .api_info
            .as_ref()
            .map(|info| info.schemas.clone())
            .unwrap_or_default();
        let content_type =
            selected_request_content_type(&operation, &self.selected_content_type);
        let body_example =
            request_body_example(&operation, &schemas, &content_type).unwrap_or_default();
        let body_language = if content_type.contains("yaml") {
            "yaml"
        } else {
            "json"
        };
        let show_line_numbers = self.settings.show_line_numbers;
        let word_wrap = self.settings.word_wrap;
        let indent_size = self.settings.indent_size as usize;
        let body_input = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(body_language)
                .line_number(show_line_numbers)
                .soft_wrap(word_wrap)
                .tab_size(TabSize {
                    tab_size: indent_size,
                    hard_tabs: false,
                })
                .folding(true)
                .default_value(body_example.clone())
        });
        let response_input = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("json")
                .line_number(true)
                .folding(true)
                .default_value("")
        });

        let preset = self.document_auth_presets.get(&document_id).cloned();
        let (auth_mode, preset_name, preset_secret) = match preset {
            Some((mode, name, secret)) => (auth_mode_value(&mode).to_string(), name, secret),
            None => (
                auth_mode_value(&self.auth_mode).to_string(),
                String::new(),
                String::new(),
            ),
        };
        let (credential_placeholder, name_placeholder) =
            auth_field_placeholders(&auth_mode);
        let bearer_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .placeholder(credential_placeholder)
                .default_value(preset_secret);
            state.set_masked(true, window, cx);
            state
        });
        observe_request_input(&bearer_input, cx, &mut subscriptions);
        let auth_name_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(name_placeholder)
                .default_value(preset_name)
        });
        observe_request_input(&auth_name_input, cx, &mut subscriptions);

        RequestTab {
            id: tab_id,
            document_id,
            operation_index: index,
            method: operation.method.clone(),
            operation_path: operation.path.clone(),
            summary: operation.summary.clone(),
            section: RequestSection::default(),
            response_section: RequestResponseSection::default(),
            server_input,
            params,
            headers,
            body_input,
            response_input,
            content_type,
            auth_mode,
            auth_name_input,
            bearer_input,
            response_raw_mode: false,
            _subscriptions: subscriptions,
        }
    }

    pub(super) fn open_request_tab(
        &mut self,
        document_id: u64,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(document_position) = self
            .documents
            .iter()
            .position(|document| document.id == document_id)
        else {
            return;
        };
        let Some(operation) = self.documents[document_position]
            .operations
            .get(index)
            .cloned()
        else {
            return;
        };
        self.welcome_screen = false;
        self.active_document = document_position;
        {
            let document = &mut self.documents[document_position];
            document.selected_operation = index;
            document.expanded_operations.insert(index);
            document.try_it_open = false;
        }
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| {
            tab.document_id == document_id
                && tab.method == operation.method
                && tab.operation_path == operation.path
        }) {
            tab.operation_index = index;
            tab.summary = operation.summary.clone();
            self.active_request_tab = Some(tab.id);
            self.request_validation_message.clear();
            self.status = format!(
                "{} {} {}",
                ui_text(&self.settings.ui_language, "Opened request tab for"),
                operation.method,
                operation.path
            );
            cx.notify();
            return;
        }

        let tab_id = self.next_request_tab_id;
        self.next_request_tab_id += 1;
        let tab = self.build_request_tab(
            tab_id,
            document_id,
            document_position,
            index,
            &operation,
            window,
            cx,
        );
        self.request_tabs.push(tab);
        self.active_request_tab = Some(tab_id);
        self.settings_tab_active = false;
        self.request_validation_message.clear();
        self.status = format!(
            "{} {} {}",
            ui_text(&self.settings.ui_language, "Opened request tab for"),
            operation.method,
            operation.path
        );
        cx.notify();
    }

    pub(super) fn switch_request_tab_operation(
        &mut self,
        document_id: u64,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab_id) = self.active_request_tab else {
            self.open_request_tab(document_id, index, window, cx);
            return;
        };
        let Some(position) = self.request_tabs.iter().position(|tab| tab.id == tab_id) else {
            self.open_request_tab(document_id, index, window, cx);
            return;
        };
        let (current_document_id, current_index) = {
            let tab = &self.request_tabs[position];
            (tab.document_id, tab.operation_index)
        };
        if current_document_id == document_id && current_index == index {
            return;
        }
        let Some(document_position) = self
            .documents
            .iter()
            .position(|document| document.id == document_id)
        else {
            return;
        };
        let Some(operation) = self.documents[document_position]
            .operations
            .get(index)
            .cloned()
        else {
            return;
        };
        if self.active_request_document == Some(current_document_id)
            && self.active_request_operation == Some(current_index)
        {
            self.cancel_request(cx);
        }
        let tab = self.build_request_tab(
            tab_id,
            document_id,
            document_position,
            index,
            &operation,
            window,
            cx,
        );
        self.request_tabs[position] = tab;
        self.welcome_screen = false;
        self.active_document = document_position;
        {
            let document = &mut self.documents[document_position];
            document.selected_operation = index;
            document.expanded_operations.insert(index);
            document.try_it_open = false;
        }
        self.active_request_tab = Some(tab_id);
        self.settings_tab_active = false;
        self.request_validation_message.clear();
        self.status = format!(
            "{} {} {}",
            ui_text(&self.settings.ui_language, "Opened request tab for"),
            operation.method,
            operation.path
        );
        cx.notify();
    }

    pub(super) fn activate_request_tab(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        let Some(tab) = self
            .request_tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .map(|tab| (tab.document_id, tab.method.clone(), tab.operation_path.clone()))
        else {
            return;
        };
        if let Some(position) = self
            .documents
            .iter()
            .position(|document| document.id == tab.0)
        {
            self.active_document = position;
        }
        self.active_request_tab = Some(tab_id);
        self.settings_tab_active = false;
        self.request_validation_message.clear();
        self.status = format!(
            "{} {} {}",
            ui_text(&self.settings.ui_language, "Opened request tab for"),
            tab.1,
            tab.2
        );
        cx.notify();
    }

    pub(super) fn close_request_tab(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        let Some(position) = self.request_tabs.iter().position(|tab| tab.id == tab_id) else {
            return;
        };
        let tab = &self.request_tabs[position];
        if self.active_request_document == Some(tab.document_id)
            && self.active_request_operation == Some(tab.operation_index)
        {
            self.cancel_request(cx);
        }
        self.request_tabs.remove(position);
        if self.active_request_tab == Some(tab_id) {
            self.active_request_tab = None;
        }
        self.status = "Closed request tab".to_string();
        cx.notify();
    }

    pub(super) fn request_tab_operation(
        &self,
        tab: &RequestTab,
    ) -> Option<(usize, Operation, Option<ApiInfo>)> {
        let document = self
            .documents
            .iter()
            .find(|document| document.id == tab.document_id)?;
        let position = document
            .operations
            .iter()
            .position(|operation| {
                operation.method == tab.method && operation.path == tab.operation_path
            })
            .or_else(|| document.operations.get(tab.operation_index).map(|_| tab.operation_index))?;
        Some((
            position,
            document.operations[position].clone(),
            document.api_info.clone(),
        ))
    }

    pub(super) fn sync_request_tab_params(
        &mut self,
        tab_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(operation) = self
            .request_tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .and_then(|tab| self.request_tab_operation(tab))
            .map(|(_, op, _)| op)
        else {
            return;
        };
        let mut added = 0usize;
        let mut new_rows = Vec::new();
        let mut new_subscriptions = Vec::new();
        if let Some(tab) = self.request_tabs.iter().find(|tab| tab.id == tab_id) {
            for parameter in &operation.parameters {
                let exists = tab.params.iter().any(|row| {
                    !row.custom
                        && row.location == parameter.location
                        && row.name == parameter.name
                });
                if !exists {
                    let seed = parameter_seed_value(parameter);
                    let placeholder = parameter
                        .schema
                        .get("type")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("any")
                        .to_string();
                    let value_input = cx.new(|cx| {
                        InputState::new(window, cx)
                            .placeholder(placeholder.clone())
                            .default_value(seed.clone())
                    });
                    observe_request_input(&value_input, cx, &mut new_subscriptions);
                    new_rows.push(RequestParamRow {
                        location: parameter.location.clone(),
                        name: parameter.name.clone(),
                        name_input: None,
                        value_input,
                        enabled: true,
                        custom: false,
                    });
                    added += 1;
                }
            }
        }
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
            tab.params.extend(new_rows);
            tab._subscriptions.extend(new_subscriptions);
        }
        if added > 0 {
            self.status = ui_text_with(
                &self.settings.ui_language,
                "Synced {count} new parameters from specification",
                &[("{count}", &added.to_string())],
            );
        }
        cx.notify();
    }

    pub(super) fn save_response_to_file(
        &mut self,
        body: String,
        headers_text: String,
        cx: &mut Context<Self>,
    ) {
        let default_name = if serde_json::from_str::<serde_json::Value>(&body).is_ok() {
            "response.json"
        } else if headers_text.to_ascii_lowercase().contains("yaml") {
            "response.yaml"
        } else if headers_text.to_ascii_lowercase().contains("xml") {
            "response.xml"
        } else {
            "response.txt"
        };
        let ui_language = self.settings.ui_language.clone();
        let workspace = cx.entity();
        cx.spawn(async move |_, cx| {
            let picked = tokio::task::spawn_blocking(move || {
                rfd::FileDialog::new()
                    .set_file_name(default_name)
                    .save_file()
            })
            .await
            .ok()
            .flatten();
            let Some(path) = picked else {
                return;
            };
            let result = atomic_write(&path, body.as_bytes());
            let _ = workspace.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        this.status = ui_text_with(
                            &ui_language,
                            "Saved response to {path}",
                            &[("{path}", &path.display().to_string())],
                        );
                    }
                    Err(error) => {
                        this.status = ui_text_with(
                            &ui_language,
                            "Could not save response: {error}",
                            &[("{error}", &error.to_string())],
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn set_request_param_enabled(
        &mut self,
        tab_id: u64,
        row_index: usize,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
            if let Some(row) = tab.params.get_mut(row_index) {
                row.enabled = enabled;
            }
        }
        self.request_validation_message.clear();
        cx.notify();
    }

    pub(super) fn remove_request_param(&mut self, tab_id: u64, row_index: usize, cx: &mut Context<Self>) {
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
            if row_index < tab.params.len() {
                tab.params.remove(row_index);
            }
        }
        self.request_validation_message.clear();
        cx.notify();
    }

    pub(super) fn add_request_param(
        &mut self,
        tab_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name_placeholder = ui_text(&self.settings.ui_language, "Name");
        let value_placeholder = ui_text(&self.settings.ui_language, "Value");
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder(name_placeholder));
        let value_input = cx.new(|cx| InputState::new(window, cx).placeholder(value_placeholder));
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
            observe_request_input(&name_input, cx, &mut tab._subscriptions);
            observe_request_input(&value_input, cx, &mut tab._subscriptions);
            tab.params.push(RequestParamRow {
                location: "query".to_string(),
                name: String::new(),
                name_input: Some(name_input),
                value_input,
                enabled: true,
                custom: true,
            });
        }
        self.request_validation_message.clear();
        cx.notify();
    }

    pub(super) fn add_request_header(&mut self, tab_id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let header_name_placeholder = ui_text(&self.settings.ui_language, "Header name");
        let header_value_placeholder = ui_text(&self.settings.ui_language, "Header value");
        let name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(header_name_placeholder));
        let value_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(header_value_placeholder));
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
            observe_request_input(&name_input, cx, &mut tab._subscriptions);
            observe_request_input(&value_input, cx, &mut tab._subscriptions);
            tab.headers.push(RequestHeaderRow {
                name_input,
                value_input,
                enabled: true,
            });
        }
        self.request_validation_message.clear();
        cx.notify();
    }

    pub(super) fn remove_request_header(&mut self, tab_id: u64, row_index: usize, cx: &mut Context<Self>) {
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
            if row_index < tab.headers.len() {
                tab.headers.remove(row_index);
            }
        }
        self.request_validation_message.clear();
        cx.notify();
    }

    pub(super) fn set_request_header_enabled(
        &mut self,
        tab_id: u64,
        row_index: usize,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
            if let Some(row) = tab.headers.get_mut(row_index) {
                row.enabled = enabled;
            }
        }
        self.request_validation_message.clear();
        cx.notify();
    }

    pub(super) fn set_request_tab_auth_mode(
        &mut self,
        tab_id: u64,
        mode: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mode = auth_mode_value(mode).to_string();
        let (credential_placeholder, name_placeholder) = auth_field_placeholders(&mode);
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
            tab.auth_mode = mode;
            tab.bearer_input.update(cx, |state, cx| {
                state.set_placeholder(credential_placeholder, window, cx);
            });
            tab.auth_name_input.update(cx, |state, cx| {
                state.set_placeholder(name_placeholder, window, cx);
            });
        }
        self.request_validation_message.clear();
        cx.notify();
    }

    pub(super) fn set_request_tab_content_type(
        &mut self,
        tab_id: u64,
        content_type: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let example = self
            .request_tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .and_then(|tab| self.request_tab_operation(tab))
            .and_then(|(_, operation, api_info)| {
                let schemas = api_info
                    .as_ref()
                    .map(|info| info.schemas.clone())
                    .unwrap_or_default();
                request_body_example(&operation, &schemas, content_type)
            });
        let language = if content_type.contains("yaml") {
            "yaml"
        } else {
            "json"
        };
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
            tab.content_type = content_type.to_string();
            let body_is_empty = tab.body_input.read(cx).value().trim().is_empty();
            tab.body_input.update(cx, |state, cx| {
                if body_is_empty {
                    if let Some(example) = &example {
                        state.set_value(example.clone(), window, cx);
                    }
                }
                state.set_highlighter(language, cx);
            });
        }
        self.request_validation_message.clear();
        cx.notify();
    }

    pub(super) fn send_request_tab(&mut self, tab_id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab_snapshot) = self
            .request_tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .map(|tab| (tab.document_id, tab.method.clone(), tab.operation_path.clone()))
        else {
            return;
        };
        let tab_ref = self
            .request_tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .expect("request tab checked above");
        let Some((operation_index, operation, _api_info)) =
            self.request_tab_operation(tab_ref)
        else {
            self.request_validation_message = ui_text(
                &self.settings.ui_language,
                "This operation is no longer in the document. Close this tab and reopen Try it out.",
            );
            cx.notify();
            return;
        };
        let document_id = tab_snapshot.0;

        let (server_override, parameter_values, extra_query, body, content_type, auth_mode, auth_name, bearer_value, extra_headers) = {
            let tab = self
                .request_tabs
                .iter_mut()
                .find(|tab| tab.id == tab_id)
                .expect("request tab checked above");
            tab.operation_index = operation_index;
            tab.response_section = RequestResponseSection::Response;
            let server_override = tab.server_input.read(cx).value().trim().to_string();
            let mut values = serde_json::Map::new();
            let mut extra_query = Vec::new();
            for row in &tab.params {
                if !row.enabled {
                    continue;
                }
                if row.custom {
                    let name = row
                        .name_input
                        .as_ref()
                        .map(|input| input.read(cx).value().trim().to_string())
                        .unwrap_or_default();
                    if !name.is_empty() {
                        extra_query.push((
                            name,
                            row.value_input.read(cx).value().to_string(),
                        ));
                    }
                    continue;
                }
                let raw = row.value_input.read(cx).value().to_string();
                if raw.trim().is_empty() {
                    continue;
                }
                let schema = operation
                    .parameters
                    .iter()
                    .find(|parameter| {
                        parameter.location == row.location && parameter.name == row.name
                    })
                    .map(|parameter| parameter.schema.clone())
                    .unwrap_or(serde_json::Value::Null);
                values.insert(
                    format!("{}.{}", row.location, row.name),
                    request_parameter_value(&schema, &raw),
                );
            }
            let parameter_values =
                serde_json::Value::Object(values).to_string();
            let extra_headers = tab
                .headers
                .iter()
                .filter(|row| row.enabled)
                .filter_map(|row| {
                    let name = row.name_input.read(cx).value().trim().to_string();
                    if name.is_empty() {
                        None
                    } else {
                        Some((name, row.value_input.read(cx).value().to_string()))
                    }
                })
                .collect::<Vec<_>>();
            let body = tab.body_input.read(cx).value().to_string();
            let content_type =
                selected_request_content_type(&operation, &tab.content_type);
            let auth_mode = tab.auth_mode.clone();
            let auth_name = tab.auth_name_input.read(cx).value().to_string();
            let bearer_value = tab.bearer_input.read(cx).value().to_string();
            (
                server_override,
                parameter_values,
                extra_query,
                body,
                content_type,
                auth_mode,
                auth_name,
                bearer_value,
                extra_headers,
            )
        };
        if let Some(document_position) = self
            .documents
            .iter()
            .position(|document| document.id == document_id)
        {
            self.active_document = document_position;
            let document = &mut self.documents[document_position];
            document.selected_operation = operation_index;
            document.expanded_operations.insert(operation_index);
            document.try_it_open = false;
        }
        self.selected_content_type = content_type.clone();
        self.auth_mode = auth_mode.clone();
        let (credential_placeholder, name_placeholder) =
            auth_field_placeholders(&auth_mode);
        self.bearer_input.update(cx, |state, cx| {
            state.set_value(bearer_value.clone(), window, cx);
            state.set_placeholder(credential_placeholder, window, cx);
        });
        self.auth_name_input.update(cx, |state, cx| {
            state.set_value(auth_name.clone(), window, cx);
            state.set_placeholder(name_placeholder, window, cx);
        });
        self.server_input.update(cx, |state, cx| {
            state.set_value(server_override.clone(), window, cx);
        });
        self.parameter_input.update(cx, |state, cx| {
            state.set_value(parameter_values.clone(), window, cx);
        });
        let body_language = if content_type.contains("yaml") {
            "yaml"
        } else {
            "json"
        };
        self.body_input.update(cx, |state, cx| {
            state.set_value(body.clone(), window, cx);
            state.set_highlighter(body_language, cx);
        });
        self.pending_extra_query = extra_query;
        self.pending_extra_headers = extra_headers;
        self.send_try_it(cx);
    }

    pub(super) fn select_request_content_type(
        &mut self,
        document_id: u64,
        index: usize,
        content_type: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_request_content_type(content_type.clone(), cx);
        self.apply_request_body_example(document_id, index, &content_type, window, cx);
    }

    pub(super) fn set_request_content_type(&mut self, content_type: String, cx: &mut Context<Self>) {
        self.selected_content_type = content_type;
        self.request_validation_message.clear();
        cx.notify();
    }

    pub(super) fn apply_request_body_example(
        &mut self,
        document_id: u64,
        index: usize,
        content_type: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.active().is_some_and(|document| {
            document.id == document_id && document.selected_operation == index
        }) {
            return;
        }
        let Some((media, schemas)) = self
            .documents
            .iter()
            .find(|document| document.id == document_id)
            .and_then(|document| {
                let media = document
                    .operations
                    .get(index)?
                    .request_body
                    .as_ref()?
                    .get("content")?
                    .as_object()?
                    .get(content_type)?
                    .clone();
                let schemas = document.api_info.as_ref()?.schemas.clone();
                Some((media, schemas))
            })
        else {
            return;
        };
        let Some(example) = api::media_type_example(&media, &schemas) else {
            return;
        };
        let example = api::format_example_for_media_type(content_type, &example, media.get("schema"));
        self.body_input.update(cx, |state, cx| {
            state.set_value(example, window, cx);
        });
    }

    pub(super) fn send_try_it(&mut self, cx: &mut Context<Self>) {
        self.request_validation_message.clear();
        let extra_query = std::mem::take(&mut self.pending_extra_query);
        let extra_headers = std::mem::take(&mut self.pending_extra_headers);
        let Some(document) = self.active() else {
            return;
        };
        let Some(operation) = document.operations.get(document.selected_operation).cloned() else {
            self.status = ui_text(
                &self.settings.ui_language,
                "Select a valid OpenAPI operation first",
            );
            cx.notify();
            return;
        };
        let document_id = document.id;
        let operation_index = document.selected_operation;
        let document_server = document
            .api_info
            .as_ref()
            .and_then(|info| info.servers.first())
            .cloned();
        self.request_result.clear();
        self.response_body_expanded = false;
        self.request_result_document = None;
        self.request_result_operation = None;
        let configured_server = self.server_input.read(cx).value().trim().to_string();
        let server = if configured_server.is_empty() {
            operation
                .servers
                .first()
                .cloned()
                .or_else(|| document_server.clone())
                .unwrap_or_default()
        } else {
            configured_server
        };
        let parameter_values = self.parameter_input.read(cx).value().to_string();
        let body = self.body_input.read(cx).value().to_string();
        let content_type = selected_request_content_type(&operation, &self.selected_content_type);
        let auth_value = self.bearer_input.read(cx).value().to_string();
        let auth_name = self.auth_name_input.read(cx).value().to_string();
        let auth = match self.auth_mode.as_str() {
            "none" | "" => AuthInput::None,
            "bearer" => AuthInput::Bearer(&auth_value),
            "basic" => AuthInput::Basic(&auth_value),
            location @ ("header" | "query" | "cookie") => AuthInput::ApiKey {
                location,
                name: &auth_name,
                value: &auth_value,
            },
            _ => {
                self.request_validation_message = ui_text(
                    &self.settings.ui_language,
                    "Choose none, bearer, basic, header, query, or cookie authentication.",
                );
                self.status = ui_text(
                    &self.settings.ui_language,
                    "Check the authentication fields",
                );
                cx.notify();
                return;
            }
        };
        let request = match api::build_request_with_extras(
            &operation,
            &server,
            &parameter_values,
            &body,
            &content_type,
            auth,
            &extra_query,
            &extra_headers,
        ) {
            Ok(request) => request,
            Err(error) => {
                self.request_validation_message = error.clone();
                self.status = ui_text(
                    &self.settings.ui_language,
                    "Check the highlighted request fields",
                );
                cx.notify();
                return;
            }
        };
        self.request_snippet = api::request_snippets(&request)
            .into_iter()
            .map(|(language, snippet)| format!("{language}\n{snippet}"))
            .collect::<Vec<_>>()
            .join("\n\n");
        let operation_path = operation.path.clone();
        self.request_result =
            ui_text(&self.settings.ui_language, "Waiting for server response…");
        self.request_result_document = Some(document_id);
        self.request_result_operation = Some(operation_index);
        self.status = ui_text_with(
            &self.settings.ui_language,
            "Sending {method} {url}…",
            &[("{method}", &request.method.to_string()), ("{url}", &request.safe_url)],
        );
        self.request_generation += 1;
        let generation = self.request_generation;
        if let Some(task) = self.active_request.take() {
            task.abort();
        }
        let request_url = request.safe_url.clone();
        let method = request.method.to_string();
        let client = self.http_client.clone();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let request_task = self.runtime.spawn(async move {
            let started = Instant::now();
            let mut builder = client.request(request.method, request.url);
            for (name, value) in request.headers {
                builder = builder.header(name, value);
            }
            if let Some(body) = request.body {
                builder = builder.body(body);
            }
            let result = async {
                let response = builder
                    .send()
                    .await
                    .map_err(|error| error.without_url().to_string())?;
                let status = response.status();
                let headers = response
                    .headers()
                    .iter()
                    .filter(|(name, _)| !matches!(name.as_str(), "set-cookie" | "authorization" | "cookie"))
                    .map(|(name, value)| {
                        format!(
                            "{}: {}",
                            name,
                            value.to_str().unwrap_or("<non-text value>")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                let (body, truncated) = read_bounded_response(response, TRY_IT_RESPONSE_LIMIT).await?;
                let duration = started.elapsed().as_millis();
                let body_size = body.len();
                let mut body = String::from_utf8_lossy(&body).into_owned();
                if truncated {
                    body.push_str("\n… response truncated at 1 MiB …");
                }
                let body = serde_json::from_str::<serde_json::Value>(&body)
                    .ok()
                    .and_then(|json| serde_json::to_string_pretty(&json).ok())
                    .unwrap_or(body);
                let body_size_summary = if truncated {
                    format!("at least {body_size} bytes")
                } else {
                    format!("{body_size} bytes")
                };
                let display = format!(
                    "HTTP {} {} · {} ms · {}\n{}\n\n{}",
                    status.as_u16(),
                    status.canonical_reason().unwrap_or("Response"),
                    duration,
                    body_size_summary,
                    headers,
                    body
                );
                Ok::<_, String>((display, status.as_u16().to_string()))
            }
            .await;
            let _ = sender.send(result);
        });
        self.active_request = Some(request_task);
        self.active_request_document = Some(document_id);
        self.active_request_operation = Some(operation_index);
        let workspace = cx.entity();
        cx.spawn(async move |_, cx| {
            if let Ok(result) = receiver.await {
                let _ = workspace.update(cx, |workspace, cx| {
                    if workspace.request_generation != generation {
                        return;
                    }
                    workspace.active_request = None;
                    workspace.active_request_document = None;
                    workspace.active_request_operation = None;
                    match result {
                        Ok((display, status)) => {
                            workspace.request_result = display;
                            workspace.status = ui_text_with(
                                &workspace.settings.ui_language,
                                "Request completed with HTTP {status}",
                                &[("{status}", &status)],
                            );
                            let timestamp = SystemTime::now()
                                .duration_since(UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_secs();
                            workspace.request_history.insert(
                                0,
                                RequestHistoryEntry {
                                    method,
                                    url: request_url,
                                    status,
                                    timestamp,
                                    operation_path,
                                },
                            );
                            workspace.request_history.truncate(100);
                            save_request_history(&workspace.request_history);
                        }
                        Err(error) => {
                            workspace.request_result = ui_text_with(
                                &workspace.settings.ui_language,
                                "Request failed: {error}",
                                &[("{error}", &error)],
                            );
                            workspace.status =
                                ui_text(&workspace.settings.ui_language, "Request failed");
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

// ---- next extracted chunk ----
    pub(super) fn cancel_request(&mut self, cx: &mut Context<Self>) {
        if let Some(task) = self.active_request.take() {
            task.abort();
            self.active_request_document = None;
            self.active_request_operation = None;
            self.request_generation += 1;
            self.request_result = "Request canceled".to_string();
            self.status = "Request canceled".to_string();
            cx.notify();
        }
    }

}
