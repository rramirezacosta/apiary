//! Try-it-out request tabs: building, sending, cancelling and history.

use super::*;

pub(super) struct RequestTabTarget<'a> {
    pub tab_id: u64,
    pub document_id: u64,
    pub document_position: usize,
    pub operation_index: usize,
    pub operation: &'a Operation,
}

impl Workspace {
    pub(super) fn build_request_tab(
        &mut self,
        target: RequestTabTarget<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> RequestTab {
        let RequestTabTarget {
            tab_id,
            document_id,
            document_position,
            operation_index: index,
            operation,
        } = target;
        let mut subscriptions = Vec::new();
        let is_grpc = operation.grpc.is_some();
        let server_placeholder = ui_text(
            &self.settings.ui_language,
            if is_grpc {
                "gRPC target (host:port)"
            } else {
                "Server URL override"
            },
        );
        let server_input = cx.new(|cx| InputState::new(window, cx).placeholder(server_placeholder));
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

        let header_name_placeholder = ui_text(
            &self.settings.ui_language,
            if is_grpc {
                "Metadata key"
            } else {
                "Header name"
            },
        );
        let header_value_placeholder = ui_text(
            &self.settings.ui_language,
            if is_grpc {
                "Metadata value"
            } else {
                "Header value"
            },
        );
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
        let content_type = if is_grpc {
            "application/json".to_string()
        } else {
            selected_request_content_type(operation, &self.selected_content_type)
        };
        let form_rows = build_initial_form_rows(
            operation,
            &content_type,
            &self.settings.ui_language,
            window,
            cx,
            &mut subscriptions,
        );
        let deadline_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(self.settings.request_timeout_seconds.to_string())
        });
        observe_request_input(&deadline_input, cx, &mut subscriptions);
        let grpc = operation.grpc.as_ref().map(|grpc| GrpcTabState {
            method_path: grpc.method_path.clone(),
            input_type: grpc.input_type.clone(),
            client_streaming: grpc.client_streaming,
            outcome: None,
            outgoing: None,
            sent_messages: 0,
            received_messages: 0,
            queued_messages: Vec::new(),
            deadline_input,
        });
        let body_example = if let Some(grpc) = &grpc {
            self.documents[document_position]
                .proto_model
                .as_ref()
                .and_then(|model| model.message(&grpc.input_type))
                .map(|message| proto::example_json(&message))
                .unwrap_or_default()
        } else {
            request_body_example(operation, &schemas, &content_type).unwrap_or_default()
        };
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
        let variables_input = if crate::graphql::is_graphql_operation(operation) {
            let variables = serde_json::from_str::<serde_json::Value>(&body_example)
                .ok()
                .and_then(|value| value.get("variables").cloned())
                .map(|variables| {
                    serde_json::to_string_pretty(&variables).unwrap_or_else(|_| "{}".to_string())
                })
                .unwrap_or_else(|| "{}".to_string());
            Some(cx.new(|cx| {
                EditorState::new(window, cx)
                    .language("json")
                    .line_number(show_line_numbers)
                    .soft_wrap(word_wrap)
                    .tab_size(TabSize {
                        tab_size: indent_size,
                        hard_tabs: false,
                    })
                    .folding(true)
                    .default_value(variables)
            }))
        } else {
            None
        };

        let preset = self.document_auth_presets.get(&document_id).cloned();
        let (auth_mode, preset_name, preset_secret) = match preset {
            Some((mode, name, secret)) => (auth_mode_value(&mode).to_string(), name, secret),
            None => (
                auth_mode_value(&self.auth_mode).to_string(),
                String::new(),
                String::new(),
            ),
        };
        let (credential_placeholder, name_placeholder) = auth_field_placeholders(&auth_mode);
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

        let server_infos = if !operation.server_infos.is_empty() {
            operation.server_infos.clone()
        } else {
            self.documents[document_position]
                .api_info
                .as_ref()
                .map(|info| info.server_infos.clone())
                .unwrap_or_default()
        };
        let mut server_var_inputs = Vec::new();
        let mut seen_vars = HashSet::new();
        for server_info in &server_infos {
            for var in &server_info.variables {
                if seen_vars.insert(var.name.clone()) {
                    let placeholder = if var.default.is_empty() {
                        var.name.clone()
                    } else {
                        var.default.clone()
                    };
                    let default_val = var.default.clone();
                    let input = cx.new(|cx| {
                        InputState::new(window, cx)
                            .placeholder(placeholder)
                            .default_value(default_val)
                    });
                    observe_request_input(&input, cx, &mut subscriptions);
                    server_var_inputs.push((var.name.clone(), input));
                }
            }
        }

        let (default_token_url, default_scopes) = self.documents[document_position]
            .api_info
            .as_ref()
            .and_then(|info| {
                info.security_schemes
                    .iter()
                    .flat_map(|scheme| scheme.oauth_flows.iter())
                    .find_map(|flow| {
                        flow.token_url
                            .as_ref()
                            .map(|url| (url.clone(), flow.scopes.join(" ")))
                    })
            })
            .unwrap_or_default();
        let oauth_token_url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://auth.example.com/oauth/token")
                .default_value(default_token_url)
        });
        let oauth_client_id_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Client ID"));
        let oauth_client_secret_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("Client secret");
            state.set_masked(true, window, cx);
            state
        });
        let oauth_scope_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Optional scopes (space-separated)")
                .default_value(default_scopes)
        });

        let persisted_query_key = format!(
            "{}::{}",
            self.documents[document_position]
                .path
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| self.documents[document_position].title.clone()),
            operation.path
        );
        let remembered_persisted_query = self
            .settings
            .persisted_query_hashes
            .get(&persisted_query_key)
            .cloned();
        RequestTab {
            id: tab_id,
            document_id,
            operation_index: index,
            method: operation.method.clone(),
            operation_path: operation.path.clone(),
            summary: operation.summary.clone(),
            section: if is_grpc {
                RequestSection::Body
            } else {
                RequestSection::default()
            },
            response_section: RequestResponseSection::default(),
            server_input,
            server_var_inputs,
            params,
            headers,
            form_rows,
            body_input,
            variables_input,
            graphql_method: "POST".to_string(),
            persisted_query: remembered_persisted_query.is_some(),
            persisted_query_hash: remembered_persisted_query,
            persisted_query_fallback: None,
            persisted_query_retry: None,
            response_input,
            content_type,
            auth_mode,
            auth_name_input,
            bearer_input,
            oauth_token_url_input,
            oauth_client_id_input,
            oauth_client_secret_input,
            oauth_scope_input,
            oauth_fetching: false,
            oauth_feedback: None,
            response_view: ResponseBodyView::default(),
            response_editor_sync_key: None,
            json_tree_state: HashMap::new(),
            allow_adhoc_body: false,
            editing_server_url: false,
            raw_response_body: String::new(),
            request_result: String::new(),
            request_validation_message: String::new(),
            request_snippets: Vec::new(),
            active_request: None,
            request_generation: 0,
            contract_report: None,
            is_sse: false,
            sse_streaming: false,
            sse_events: Vec::new(),
            sse_bytes: 0,
            sse_truncated: false,
            grpc,
            _subscriptions: subscriptions,
        }
    }

    pub(super) fn set_graphql_method(&mut self, tab_id: u64, method: &str, cx: &mut Context<Self>) {
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
            tab.graphql_method = method.to_string();
            cx.notify();
        }
    }

    pub(super) fn set_persisted_query(
        &mut self,
        tab_id: u64,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(position) = self.request_tabs.iter().position(|tab| tab.id == tab_id) else {
            return;
        };
        let key = self.persisted_query_key(&self.request_tabs[position]);
        let hash = if enabled {
            serde_json::from_str::<serde_json::Value>(
                &self.request_tabs[position].body_input.read(cx).value(),
            )
            .ok()
            .and_then(|envelope| {
                envelope
                    .get("query")
                    .and_then(serde_json::Value::as_str)
                    .map(crate::graphql::persisted_query_hash)
            })
        } else {
            None
        };
        if let Some(hash) = &hash {
            self.remember_persisted_query(key, hash.clone());
        }
        let tab = &mut self.request_tabs[position];
        tab.persisted_query = enabled;
        tab.persisted_query_hash = hash;
        cx.notify();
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
            RequestTabTarget {
                tab_id,
                document_id,
                document_position,
                operation_index: index,
                operation: &operation,
            },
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
        // If another request tab is already open for this endpoint, focus it instead of duplicating.
        if let Some(existing_id) = self
            .request_tabs
            .iter()
            .find(|tab| tab.document_id == document_id && tab.operation_index == index)
            .map(|tab| tab.id)
        {
            self.activate_request_tab(existing_id, cx);
            return;
        }
        // Non-destructive switching: only replace the current tab if it has no response,
        // no in-flight request, and no custom body/headers/auth edits.
        let current_has_state = {
            let tab = &self.request_tabs[position];
            !tab.request_result.is_empty()
                || tab.active_request.is_some()
                || tab.auth_mode != "none"
                || tab
                    .headers
                    .iter()
                    .any(|h| !h.name_input.read(cx).value().trim().is_empty())
                || tab.params.iter().any(|p| p.custom)
                || tab.allow_adhoc_body
        };
        if current_has_state {
            self.open_request_tab(document_id, index, window, cx);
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
        if let Some(task) = self.request_tabs[position].active_request.take() {
            task.abort();
        }
        if self.active_request_document == Some(current_document_id)
            && self.active_request_operation == Some(current_index)
        {
            self.cancel_request(cx);
        }
        let tab = self.build_request_tab(
            RequestTabTarget {
                tab_id,
                document_id,
                document_position,
                operation_index: index,
                operation: &operation,
            },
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
            .map(|tab| {
                (
                    tab.document_id,
                    tab.method.clone(),
                    tab.operation_path.clone(),
                )
            })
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
        if let Some(task) = self.request_tabs[position].active_request.take() {
            task.abort();
        }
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
            .or_else(|| {
                document
                    .operations
                    .get(tab.operation_index)
                    .map(|_| tab.operation_index)
            })?;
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
                    !row.custom && row.location == parameter.location && row.name == parameter.name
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
        let runtime = self.runtime.clone();
        let workspace = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let outcome = runtime
                .spawn_blocking(move || {
                    let path = rfd::FileDialog::new()
                        .set_file_name(default_name)
                        .save_file()?;
                    Some((path.clone(), atomic_write(&path, body.as_bytes())))
                })
                .await
                .ok()
                .flatten();
            let Some((path, result)) = outcome else {
                return;
            };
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
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
            && let Some(row) = tab.params.get_mut(row_index)
        {
            row.enabled = enabled;
        }
        self.request_validation_message.clear();
        cx.notify();
    }

    pub(super) fn remove_request_param(
        &mut self,
        tab_id: u64,
        row_index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
            && row_index < tab.params.len()
        {
            let removed = tab.params.remove(row_index);
            if let Some((base, _)) = removed.name.rsplit_once('.') {
                let names = tab
                    .params
                    .iter()
                    .map(|row| row.name.clone())
                    .collect::<Vec<_>>();
                for (row, name) in tab
                    .params
                    .iter_mut()
                    .zip(reindexed_list_names(&names, base))
                {
                    row.name = name;
                }
            }
        }
        self.request_validation_message.clear();
        cx.notify();
    }

    /// Moves a list item up or down by swapping its index with its neighbor.
    pub(super) fn move_request_param_item(
        &mut self,
        tab_id: u64,
        row_index: usize,
        delta: isize,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
            let mut names = tab
                .params
                .iter()
                .map(|row| row.name.clone())
                .collect::<Vec<_>>();
            if move_list_item(&mut names, row_index, delta) {
                for (row, name) in tab.params.iter_mut().zip(names) {
                    row.name = name;
                }
                cx.notify();
            }
        }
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

    /// Appends the next indexed row for a list argument (`base.0`, `base.1`, …).
    pub(super) fn add_request_param_item(
        &mut self,
        tab_id: u64,
        base: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab_position) = self.request_tabs.iter().position(|tab| tab.id == tab_id) else {
            return;
        };
        // Adding to a plain list row converts it into an indexed family.
        if let Some(row) = self.request_tabs[tab_position]
            .params
            .iter_mut()
            .find(|row| row.name == base)
        {
            row.name = format!("{base}.0");
        }
        let next_index = next_list_index(
            &self.request_tabs[tab_position]
                .params
                .iter()
                .map(|row| row.name.as_str())
                .collect::<Vec<_>>(),
            base,
        );
        let placeholder = ui_text(&self.settings.ui_language, "Value");
        let value_input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let mut subscriptions = Vec::new();
        observe_request_input(&value_input, cx, &mut subscriptions);
        let tab = &mut self.request_tabs[tab_position];
        tab.params.push(RequestParamRow {
            location: "argument".to_string(),
            name: format!("{base}.{next_index}"),
            name_input: None,
            value_input,
            enabled: true,
            custom: false,
        });
        tab._subscriptions.extend(subscriptions);
        self.request_validation_message.clear();
        cx.notify();
    }

    /// Adds a file-upload row for GraphQL multipart requests.
    pub(super) fn add_request_upload_row(
        &mut self,
        tab_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name_placeholder = ui_text(&self.settings.ui_language, "Variable path (e.g. avatar)");
        let value_placeholder = ui_text(&self.settings.ui_language, "File path");
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder(name_placeholder));
        let value_input = cx.new(|cx| InputState::new(window, cx).placeholder(value_placeholder));
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
            observe_request_input(&name_input, cx, &mut tab._subscriptions);
            observe_request_input(&value_input, cx, &mut tab._subscriptions);
            tab.form_rows.push(RequestFormRow {
                name_input,
                value_input,
                kind: FormFieldKind::File,
                file_path: None,
                enabled: true,
            });
        }
        cx.notify();
    }

    pub(super) fn add_request_header(
        &mut self,
        tab_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

    pub(super) fn remove_request_header(
        &mut self,
        tab_id: u64,
        row_index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
            && row_index < tab.headers.len()
        {
            tab.headers.remove(row_index);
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
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
            && let Some(row) = tab.headers.get_mut(row_index)
        {
            row.enabled = enabled;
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
                if body_is_empty && let Some(example) = &example {
                    state.set_value(example.clone(), window, cx);
                }
                state.set_highlighter(language, cx);
            });
        }
        if content_type.eq_ignore_ascii_case("multipart/form-data")
            || content_type.eq_ignore_ascii_case("application/x-www-form-urlencoded")
        {
            let needs_seed = self
                .request_tabs
                .iter()
                .find(|tab| tab.id == tab_id)
                .is_some_and(|tab| {
                    tab.form_rows.is_empty()
                        || (tab.form_rows.len() == 1
                            && tab.form_rows[0]
                                .name_input
                                .read(cx)
                                .value()
                                .trim()
                                .is_empty()
                            && tab.form_rows[0]
                                .value_input
                                .read(cx)
                                .value()
                                .trim()
                                .is_empty()
                            && tab.form_rows[0].file_path.is_none())
                });
            if needs_seed
                && let Some(operation) = self
                    .request_tabs
                    .iter()
                    .find(|tab| tab.id == tab_id)
                    .and_then(|tab| self.request_tab_operation(tab))
                    .map(|(_, op, _)| op)
            {
                let mut subs = Vec::new();
                let seeded = build_initial_form_rows(
                    &operation,
                    content_type,
                    &self.settings.ui_language,
                    window,
                    cx,
                    &mut subs,
                );
                if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
                    tab.form_rows = seeded;
                    tab._subscriptions.extend(subs);
                }
            }
        }
        self.request_validation_message.clear();
        cx.notify();
    }

    pub(super) fn add_request_form_row(
        &mut self,
        tab_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name_placeholder = ui_text(&self.settings.ui_language, "Field name");
        let value_placeholder = ui_text(&self.settings.ui_language, "Field value");
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder(name_placeholder));
        let value_input = cx.new(|cx| InputState::new(window, cx).placeholder(value_placeholder));
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
            observe_request_input(&name_input, cx, &mut tab._subscriptions);
            observe_request_input(&value_input, cx, &mut tab._subscriptions);
            tab.form_rows.push(RequestFormRow {
                name_input,
                value_input,
                kind: FormFieldKind::Text,
                file_path: None,
                enabled: true,
            });
        }
        self.request_validation_message.clear();
        cx.notify();
    }

    pub(super) fn remove_request_form_row(
        &mut self,
        tab_id: u64,
        row_index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
            && row_index < tab.form_rows.len()
        {
            tab.form_rows.remove(row_index);
        }
        self.request_validation_message.clear();
        cx.notify();
    }

    pub(super) fn set_request_form_row_enabled(
        &mut self,
        tab_id: u64,
        row_index: usize,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
            && let Some(row) = tab.form_rows.get_mut(row_index)
        {
            row.enabled = enabled;
        }
        self.request_validation_message.clear();
        cx.notify();
    }

    pub(super) fn toggle_request_form_row_kind(
        &mut self,
        tab_id: u64,
        row_index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
            && let Some(row) = tab.form_rows.get_mut(row_index)
        {
            row.kind = match row.kind {
                FormFieldKind::Text => FormFieldKind::File,
                FormFieldKind::File => FormFieldKind::Text,
            };
        }
        self.request_validation_message.clear();
        cx.notify();
    }

    pub(super) fn pick_request_form_file(
        &mut self,
        tab_id: u64,
        row_index: usize,
        cx: &mut Context<Self>,
    ) {
        let runtime = self.runtime.clone();
        let workspace = cx.entity();
        cx.spawn(async move |_, cx| {
            let picked = runtime
                .spawn_blocking(move || rfd::FileDialog::new().pick_file())
                .await
                .ok()
                .flatten();
            let Some(path) = picked else {
                return;
            };
            workspace.update(cx, |this, cx| {
                if let Some(tab) = this.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
                    && let Some(row) = tab.form_rows.get_mut(row_index)
                {
                    row.kind = FormFieldKind::File;
                    row.file_path = Some(path);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn add_manual_cookie(
        &mut self,
        default_domain: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let domain_raw = self
            .new_cookie_domain_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        let name = self
            .new_cookie_name_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        let value = self
            .new_cookie_value_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        let domain = if domain_raw.is_empty() {
            default_domain.to_ascii_lowercase()
        } else {
            domain_raw.trim_start_matches('.').to_ascii_lowercase()
        };
        if domain.is_empty() || name.is_empty() {
            self.status = "Enter a domain and cookie name".to_string();
            cx.notify();
            return;
        }
        self.cookie_jar.upsert(api::StoredCookie {
            domain,
            host_only: true,
            path: "/".to_string(),
            name: name.clone(),
            value,
            secure: false,
            http_only: false,
            expires_at: None,
        });
        self.new_cookie_name_input
            .update(cx, |s, cx| s.set_value(String::new(), window, cx));
        self.new_cookie_value_input
            .update(cx, |s, cx| s.set_value(String::new(), window, cx));
        self.status = format!("Saved cookie `{name}`");
        cx.notify();
    }

    pub(super) fn remove_cookie(
        &mut self,
        domain: &str,
        path: &str,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        self.cookie_jar.remove(domain, path, name);
        self.status = format!("Removed cookie `{name}`");
        cx.notify();
    }

    pub(super) fn clear_cookies(&mut self, cx: &mut Context<Self>) {
        self.cookie_jar.clear();
        self.status = "Cleared all session cookies".to_string();
        cx.notify();
    }

    pub(super) fn send_request_tab(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        let Some(tab_position) = self.request_tabs.iter().position(|tab| tab.id == tab_id) else {
            return;
        };
        if self.request_tabs[tab_position].grpc.is_some() {
            self.send_grpc_request_tab(tab_id, cx);
            return;
        }
        let resolved = self.request_tab_operation(&self.request_tabs[tab_position]);
        let Some((operation_index, operation, api_info)) = resolved else {
            let msg = ui_text(
                &self.settings.ui_language,
                "This operation is no longer in the document. Close this tab and reopen Try it out.",
            );
            self.request_tabs[tab_position].request_validation_message = msg.clone();
            self.request_validation_message = msg;
            cx.notify();
            return;
        };
        let document_id = self.request_tabs[tab_position].document_id;
        // GraphQL endpoints are reached at the server URL itself: the synthetic
        // operation path only identifies the root field inside the preview.
        let mut request_operation = if crate::graphql::is_graphql_operation(&operation) {
            let mut normalized = operation.clone();
            normalized.path.clear();
            normalized
        } else {
            operation.clone()
        };
        let is_graphql_subscription = crate::graphql::is_subscription_operation(&operation);
        let env_vars = self.active_env_variables();
        let schemas = api_info
            .as_ref()
            .map(|info| info.schemas.clone())
            .unwrap_or_default();

        let (
            mut server,
            parameter_values,
            extra_query,
            mut raw_body_text,
            mut form_fields,
            mut content_type,
            auth_mode,
            auth_name,
            bearer_value,
            mut extra_headers,
        ) = {
            let tab = &mut self.request_tabs[tab_position];
            tab.operation_index = operation_index;
            tab.request_validation_message.clear();
            let raw_server_override = tab.server_input.read(cx).value().trim().to_string();
            let server_var_overrides: HashMap<String, String> = tab
                .server_var_inputs
                .iter()
                .map(|(name, input)| (name.clone(), input.read(cx).value().trim().to_string()))
                .collect();
            let base_server = if raw_server_override.is_empty() {
                operation
                    .server_infos
                    .first()
                    .or_else(|| api_info.as_ref().and_then(|info| info.server_infos.first()))
                    .map(|info| info.resolve(&server_var_overrides))
                    .or_else(|| operation.servers.first().cloned())
                    .or_else(|| {
                        api_info
                            .as_ref()
                            .and_then(|info| info.servers.first())
                            .cloned()
                    })
                    .unwrap_or_default()
            } else {
                let mut resolved_override = raw_server_override;
                for (name, value) in &server_var_overrides {
                    if !value.is_empty() {
                        resolved_override =
                            resolved_override.replace(&format!("{{{name}}}"), value);
                    }
                }
                resolved_override
            };
            let server = api::substitute_env_vars(&base_server, &env_vars);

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
                        let raw_val = row.value_input.read(cx).value().to_string();
                        extra_query.push((name, api::substitute_env_vars(&raw_val, &env_vars)));
                    }
                    continue;
                }
                let raw = api::substitute_env_vars(&row.value_input.read(cx).value(), &env_vars);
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
            let parameter_values = serde_json::Value::Object(values).to_string();
            let extra_headers = tab
                .headers
                .iter()
                .filter(|row| row.enabled)
                .filter_map(|row| {
                    let name = row.name_input.read(cx).value().trim().to_string();
                    if name.is_empty() {
                        None
                    } else {
                        let val =
                            api::substitute_env_vars(&row.value_input.read(cx).value(), &env_vars);
                        Some((name, val))
                    }
                })
                .collect::<Vec<_>>();
            let mut raw_body_text =
                api::substitute_env_vars(&tab.body_input.read(cx).value(), &env_vars);
            // GraphQL variables live in their own editor; fold them into the
            // JSON envelope right before the request is built.
            if let Some(variables_input) = &tab.variables_input {
                match crate::graphql::merge_variables(
                    &raw_body_text,
                    &variables_input.read(cx).value(),
                ) {
                    Ok(merged) => raw_body_text = merged,
                    Err(error) => {
                        tab.request_validation_message = error;
                        cx.notify();
                        return;
                    }
                }
            }
            if crate::graphql::is_graphql_operation(&operation) {
                raw_body_text =
                    crate::graphql::merge_argument_values(&raw_body_text, &parameter_values);
                if tab.persisted_query {
                    if let Some(retry) = tab.persisted_query_retry.take() {
                        raw_body_text = retry;
                    } else {
                        match crate::graphql::persisted_query_request(&raw_body_text) {
                            Ok(request) => {
                                raw_body_text = request.hash_only;
                                tab.persisted_query_hash = Some(request.hash);
                                tab.persisted_query_fallback = Some(request.full);
                            }
                            Err(error) => {
                                tab.request_validation_message = error;
                                cx.notify();
                                return;
                            }
                        }
                    }
                }
            }
            let content_type = if !tab.content_type.trim().is_empty() {
                tab.content_type.clone()
            } else {
                selected_request_content_type(&operation, &tab.content_type)
            };
            let form_fields: Vec<(String, String, FormFieldKind, Option<PathBuf>)> = tab
                .form_rows
                .iter()
                .filter(|row| row.enabled)
                .filter_map(|row| {
                    let name = row.name_input.read(cx).value().trim().to_string();
                    if name.is_empty() {
                        None
                    } else {
                        let val =
                            api::substitute_env_vars(&row.value_input.read(cx).value(), &env_vars);
                        Some((name, val, row.kind, row.file_path.clone()))
                    }
                })
                .collect();
            let auth_mode = tab.auth_mode.clone();
            let auth_name =
                api::substitute_env_vars(&tab.auth_name_input.read(cx).value(), &env_vars);
            let bearer_value =
                api::substitute_env_vars(&tab.bearer_input.read(cx).value(), &env_vars);
            (
                server,
                parameter_values,
                extra_query,
                raw_body_text,
                form_fields,
                content_type,
                auth_mode,
                auth_name,
                bearer_value,
                extra_headers,
            )
        };

        // GraphQL subscriptions are delivered as Server-Sent Events when the
        // endpoint supports the stream; the response path already handles SSE.
        if is_graphql_subscription
            && !extra_headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
        {
            extra_headers.push(("Accept".to_string(), "text/event-stream".to_string()));
        }

        // Remember the persisted-query hash so it survives restarts.
        if self.request_tabs[tab_position].persisted_query
            && let Some(hash) = self.request_tabs[tab_position].persisted_query_hash.clone()
        {
            let key = self.persisted_query_key(&self.request_tabs[tab_position]);
            self.remember_persisted_query(key, hash);
        }

        // WebSocket subscriptions (`graphql-transport-ws`) bypass the HTTP
        // request builder, which only accepts http(s) endpoints.
        if is_graphql_subscription && (server.starts_with("ws://") || server.starts_with("wss://"))
        {
            let payload = match serde_json::from_str::<serde_json::Value>(&raw_body_text) {
                Ok(value) if value.get("query").is_some() => value,
                _ => {
                    let message = ui_text(
                        &self.settings.ui_language,
                        "The request body must be a JSON object with a `query` field",
                    );
                    self.request_tabs[tab_position].request_validation_message = message.clone();
                    self.status = message;
                    cx.notify();
                    return;
                }
            };
            let mut handshake_headers = extra_headers.clone();
            api::apply_auth(
                &auth_mode,
                &auth_name,
                &bearer_value,
                &mut server,
                &mut handshake_headers,
            );
            let now_secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            if let Ok(parsed) = url::Url::parse(&server)
                && let Some(cookie) = self.cookie_jar.cookie_header_for_url(&parsed, now_secs)
            {
                handshake_headers.push(("Cookie".to_string(), cookie));
            }
            let generation = {
                let tab = &mut self.request_tabs[tab_position];
                tab.request_result = ui_text(
                    &self.settings.ui_language,
                    "Connecting to the GraphQL subscription…",
                );
                tab.raw_response_body.clear();
                tab.json_tree_state.clear();
                tab.contract_report = None;
                tab.is_sse = true;
                tab.sse_streaming = true;
                tab.sse_events.clear();
                tab.sse_bytes = 0;
                tab.sse_truncated = false;
                tab.response_section = RequestResponseSection::Response;
                tab.request_generation += 1;
                if let Some(old_task) = tab.active_request.take() {
                    old_task.abort();
                }
                tab.request_generation
            };
            let safe_url = api::safe_url_for_display(&server);
            self.status = ui_text_with(
                &self.settings.ui_language,
                "Subscribing over {url}…",
                &[("{url}", &safe_url)],
            );

            enum SubscriptionUpdate {
                Started(String),
                Event(api::SseEvent),
                Completed,
                Failed(String),
            }

            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<SubscriptionUpdate>();
            let server_for_task = server.clone();
            let safe_url_for_task = safe_url.clone();
            let request_task = self.runtime.spawn(async move {
                let started = Instant::now();
                let request = match crate::graphql::subscription::handshake_request(
                    &server_for_task,
                    &handshake_headers,
                ) {
                    Ok(request) => request,
                    Err(error) => {
                        let _ = tx.send(SubscriptionUpdate::Failed(error));
                        return;
                    }
                };
                let (mut socket, response) =
                    match crate::graphql::subscription::connect(request).await {
                        Ok(pair) => pair,
                        Err(error) => {
                            let _ = tx.send(SubscriptionUpdate::Failed(format!(
                                "WebSocket connection failed: {error}"
                            )));
                            return;
                        }
                    };
                let protocol = crate::graphql::subscription::protocol_from_response(&response);
                let mut count = 0usize;
                crate::graphql::subscription::run_subscription(
                    &mut socket,
                    payload,
                    protocol,
                    |event| match event {
                        crate::graphql::subscription::SubscriptionEvent::Started => {
                            let _ = tx.send(SubscriptionUpdate::Started(format!(
                                "Connected to {safe_url_for_task}"
                            )));
                        }
                        crate::graphql::subscription::SubscriptionEvent::Next { id, data } => {
                            let data = serde_json::to_string_pretty(&data)
                                .unwrap_or_else(|_| data.to_string());
                            let _ = tx.send(SubscriptionUpdate::Event(api::SseEvent {
                                index: count,
                                elapsed_ms: started.elapsed().as_millis(),
                                event_type: "next".to_string(),
                                id,
                                data,
                                retry: None,
                            }));
                            count += 1;
                        }
                        crate::graphql::subscription::SubscriptionEvent::Completed => {
                            let _ = tx.send(SubscriptionUpdate::Completed);
                        }
                        crate::graphql::subscription::SubscriptionEvent::Failed(error) => {
                            let _ = tx.send(SubscriptionUpdate::Failed(error));
                        }
                    },
                )
                .await;
            });
            self.request_tabs[tab_position].active_request = Some(request_task);

            let workspace = cx.entity();
            cx.spawn(async move |_, cx| {
                while let Some(update) = rx.recv().await {
                    workspace.update(cx, |workspace, cx| {
                        let Some(tab) = workspace
                            .request_tabs
                            .iter_mut()
                            .find(|tab| tab.id == tab_id && tab.request_generation == generation)
                        else {
                            return;
                        };
                        match update {
                            SubscriptionUpdate::Started(message) => {
                                tab.request_result = message;
                            }
                            SubscriptionUpdate::Event(event) => {
                                const MAX_WS_STREAM_BYTES: usize = 4 * 1024 * 1024;
                                const MAX_WS_STREAM_EVENTS: usize = 5_000;
                                if let Some(issue) =
                                    crate::graphql::subscription_event_issue(&event.data)
                                {
                                    tab.request_validation_message = issue;
                                }
                                let next_bytes = tab.raw_response_body.len() + event.data.len() + 1;
                                if next_bytes <= MAX_WS_STREAM_BYTES
                                    && tab.sse_events.len() < MAX_WS_STREAM_EVENTS
                                {
                                    tab.raw_response_body.push_str(&event.data);
                                    tab.raw_response_body.push('\n');
                                    tab.sse_bytes = tab.raw_response_body.len();
                                    tab.sse_events.push(event);
                                } else {
                                    tab.sse_truncated = true;
                                }
                                let count = tab.sse_events.len();
                                tab.request_result = format!(
                                    "{}\n\n{}",
                                    ui_text_with(
                                        &workspace.settings.ui_language,
                                        "WebSocket subscription · {count} event(s)",
                                        &[("{count}", &count.to_string())],
                                    ),
                                    tab.raw_response_body
                                );
                            }
                            SubscriptionUpdate::Completed => {
                                tab.sse_streaming = false;
                                tab.active_request = None;
                                workspace.status = ui_text(
                                    &workspace.settings.ui_language,
                                    "GraphQL subscription completed",
                                );
                            }
                            SubscriptionUpdate::Failed(error) => {
                                tab.sse_streaming = false;
                                tab.active_request = None;
                                tab.request_result = error.clone();
                                workspace.status = ui_text_with(
                                    &workspace.settings.ui_language,
                                    "GraphQL subscription failed: {error}",
                                    &[("{error}", &error)],
                                );
                            }
                        }
                        cx.notify();
                    });
                }
            })
            .detach();
            return;
        }

        // `{ "__file": "path" }` markers and file-upload rows become a GraphQL
        // multipart request (`operations` + `map` + one part per file).
        let mut has_uploads = false;
        if crate::graphql::is_graphql_operation(&operation)
            && let Ok(mut envelope) = serde_json::from_str::<serde_json::Value>(&raw_body_text)
        {
            let file_rows = form_fields
                .iter()
                .filter(|(_, _, kind, _)| matches!(kind, FormFieldKind::File))
                .filter_map(|(name, _, _, path)| {
                    path.as_ref()
                        .map(|path| (name.clone(), path.display().to_string()))
                })
                .collect::<Vec<_>>();
            if !file_rows.is_empty()
                && envelope.get("variables").is_none()
                && let Some(object) = envelope.as_object_mut()
            {
                object.insert(
                    "variables".to_string(),
                    serde_json::Value::Object(serde_json::Map::new()),
                );
            }
            let uploads = envelope
                .get_mut("variables")
                .map(|variables| crate::graphql::collect_uploads(variables, &file_rows))
                .unwrap_or_default();
            if !uploads.is_empty() {
                has_uploads = true;
                let operations = envelope.to_string();
                let map = serde_json::Value::Object(
                    uploads
                        .iter()
                        .map(|upload| {
                            (
                                upload.part.clone(),
                                serde_json::json!([upload.variable_path]),
                            )
                        })
                        .collect(),
                );
                form_fields.clear();
                form_fields.push((
                    "operations".to_string(),
                    operations,
                    FormFieldKind::Text,
                    None,
                ));
                form_fields.push((
                    "map".to_string(),
                    map.to_string(),
                    FormFieldKind::Text,
                    None,
                ));
                for upload in uploads {
                    form_fields.push((
                        upload.part,
                        upload.file.clone(),
                        FormFieldKind::File,
                        Some(PathBuf::from(upload.file)),
                    ));
                }
                content_type = "multipart/form-data".to_string();
            }
        }

        // GraphQL over GET moves the envelope into the URL query string.
        let graphql_get = !has_uploads
            && crate::graphql::is_graphql_operation(&operation)
            && self.request_tabs[tab_position]
                .graphql_method
                .eq_ignore_ascii_case("get");
        if graphql_get {
            match crate::graphql::get_request_url(&server, &raw_body_text) {
                Ok(url) => {
                    server = url;
                    raw_body_text.clear();
                    request_operation.method = "GET".to_string();
                    request_operation.request_body = None;
                }
                Err(error) => {
                    self.request_tabs[tab_position].request_validation_message = error.clone();
                    self.status = error;
                    cx.notify();
                    return;
                }
            }
        }

        let is_multipart = content_type.eq_ignore_ascii_case("multipart/form-data");
        let is_urlencoded = content_type.eq_ignore_ascii_case("application/x-www-form-urlencoded");

        let (body, multipart_payload) = if is_multipart {
            let mut fields = Vec::new();
            let mut snippet_fields = Vec::new();
            for (name, val, kind, file_path) in &form_fields {
                match kind {
                    FormFieldKind::Text => {
                        fields.push(api::MultipartField {
                            name: name.clone(),
                            value: api::MultipartValue::Text(val.clone()),
                        });
                        snippet_fields.push((name.clone(), val.clone(), false));
                    }
                    FormFieldKind::File => {
                        let Some(path) = file_path else {
                            self.request_tabs[tab_position].request_validation_message =
                                format!("Choose a file for multipart field `{name}`");
                            self.status = "Select a file before sending".to_string();
                            cx.notify();
                            return;
                        };
                        const MAX_MULTIPART_FILE_BYTES: u64 = 50 * 1024 * 1024;
                        let bytes = match fs::metadata(path) {
                            Ok(meta) if !meta.is_file() => {
                                self.request_tabs[tab_position].request_validation_message =
                                    format!("`{}` is not a regular file", path.display());
                                self.status = "Could not read file for upload".to_string();
                                cx.notify();
                                return;
                            }
                            Ok(meta) if meta.len() > MAX_MULTIPART_FILE_BYTES => {
                                self.request_tabs[tab_position].request_validation_message =
                                    format!("`{}` exceeds the 50 MiB upload limit", path.display());
                                self.status = "Upload file exceeds 50 MiB limit".to_string();
                                cx.notify();
                                return;
                            }
                            Err(err) => {
                                self.request_tabs[tab_position].request_validation_message =
                                    format!("Could not read `{}`: {err}", path.display());
                                self.status = "Could not read file for upload".to_string();
                                cx.notify();
                                return;
                            }
                            Ok(_) => match fs::File::open(path).and_then(|file| {
                                use std::io::Read as _;
                                let mut buf = Vec::new();
                                file.take(MAX_MULTIPART_FILE_BYTES + 1)
                                    .read_to_end(&mut buf)?;
                                Ok(buf)
                            }) {
                                Ok(b) if (b.len() as u64) <= MAX_MULTIPART_FILE_BYTES => b,
                                Ok(_) => {
                                    self.request_tabs[tab_position].request_validation_message = format!(
                                        "`{}` exceeds the 50 MiB upload limit",
                                        path.display()
                                    );
                                    self.status = "Upload file exceeds 50 MiB limit".to_string();
                                    cx.notify();
                                    return;
                                }
                                Err(err) => {
                                    self.request_tabs[tab_position].request_validation_message =
                                        format!("Could not read `{}`: {err}", path.display());
                                    self.status = "Could not read file for upload".to_string();
                                    cx.notify();
                                    return;
                                }
                            },
                        };
                        let filename = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("file")
                            .to_string();
                        let mime = api::guess_mime_type(&filename).to_string();
                        fields.push(api::MultipartField {
                            name: name.clone(),
                            value: api::MultipartValue::File {
                                filename: filename.clone(),
                                content_type: mime,
                                bytes,
                            },
                        });
                        snippet_fields.push((name.clone(), path.display().to_string(), true));
                    }
                }
            }
            if fields.is_empty() {
                (String::new(), None)
            } else {
                let nanos = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                let boundary = format!("----ApiaryBoundary{nanos:x}");
                let bytes = api::encode_multipart_form(&fields, &boundary);
                (String::new(), Some((boundary, bytes, snippet_fields)))
            }
        } else if is_urlencoded {
            let pairs: Vec<(String, String)> = form_fields
                .iter()
                .map(|(k, v, _, _)| (k.clone(), v.clone()))
                .collect();
            (api::encode_form_urlencoded(&pairs), None)
        } else {
            (raw_body_text, None)
        };

        let auth = match auth_mode.as_str() {
            "none" | "" => AuthInput::None,
            "bearer" => AuthInput::Bearer(&bearer_value),
            "basic" => AuthInput::Basic(&bearer_value),
            location @ ("header" | "query" | "cookie") => AuthInput::ApiKey {
                location,
                name: &auth_name,
                value: &bearer_value,
            },
            _ => {
                let message = ui_text(
                    &self.settings.ui_language,
                    "Choose none, bearer, basic, header, query, or cookie authentication.",
                );
                self.request_tabs[tab_position].request_validation_message = message;
                self.status = ui_text(
                    &self.settings.ui_language,
                    "Check the authentication fields",
                );
                cx.notify();
                return;
            }
        };

        let body_for_builder = if multipart_payload.is_some() {
            "__multipart__"
        } else {
            &body
        };

        let mut request = match api::build_request_with_extras(
            &request_operation,
            &server,
            &parameter_values,
            body_for_builder,
            &content_type,
            auth,
            RequestExtras {
                query: &extra_query,
                headers: &extra_headers,
            },
        ) {
            Ok(request) => request,
            Err(error) => {
                self.request_tabs[tab_position].request_validation_message = error;
                self.status = ui_text(
                    &self.settings.ui_language,
                    "Check the highlighted request fields",
                );
                cx.notify();
                return;
            }
        };

        if let Some((boundary, bytes, snippet_fields)) = multipart_payload {
            request.body = None;
            request.raw_body_bytes = Some(bytes);
            request.multipart_fields = snippet_fields;
            request
                .headers
                .retain(|(name, _)| name != reqwest::header::CONTENT_TYPE);
            if let Ok(ct_val) = reqwest::header::HeaderValue::from_str(&format!(
                "multipart/form-data; boundary={boundary}"
            )) {
                request
                    .headers
                    .push((reqwest::header::CONTENT_TYPE, ct_val));
            }
        }

        // Inject matching session cookies from the Cookie Jar.
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        if let Some(jar_cookie) = self
            .cookie_jar
            .cookie_header_for_url(&request.url, now_secs)
        {
            if let Some((_, existing_val)) = request
                .headers
                .iter_mut()
                .find(|(name, _)| name == reqwest::header::COOKIE)
            {
                let merged = format!(
                    "{jar_cookie}; {}",
                    existing_val.to_str().unwrap_or_default()
                );
                if let Ok(val) = reqwest::header::HeaderValue::from_str(&merged) {
                    *existing_val = val;
                }
            } else if let Ok(val) = reqwest::header::HeaderValue::from_str(&jar_cookie) {
                request.headers.push((reqwest::header::COOKIE, val));
            }
        }

        let snippets = api::request_snippets(&request);
        let client = self.streaming_http_client_for_url(&request.url);
        let request_timeout = Duration::from_secs(self.settings.request_timeout_seconds);
        let request_url = request.safe_url.clone();
        let method = request.method.to_string();
        let operation_path = operation.path.clone();
        let safe_server_url = api::safe_url_for_display(&server);
        let safe_headers: Vec<(String, String)> = extra_headers
            .iter()
            .filter(|(k, _)| !api::is_sensitive_name(k))
            .cloned()
            .collect();
        let safe_query: Vec<(String, String)> = extra_query
            .iter()
            .filter(|(k, _)| !api::is_sensitive_name(k))
            .cloned()
            .collect();
        let history_content_type = content_type.clone();
        let safe_body_preview = if body.trim().is_empty() || body.len() > 8192 {
            String::new()
        } else {
            api::redact_json_body(&body).unwrap_or_default()
        };

        let generation = {
            let tab = &mut self.request_tabs[tab_position];
            tab.request_snippets = snippets;
            tab.request_result =
                ui_text(&self.settings.ui_language, "Waiting for server response…");
            tab.raw_response_body.clear();
            tab.json_tree_state.clear();
            tab.contract_report = None;
            tab.is_sse = false;
            tab.sse_streaming = false;
            tab.sse_events.clear();
            tab.sse_bytes = 0;
            tab.sse_truncated = false;
            tab.response_section = RequestResponseSection::Response;
            tab.request_generation += 1;
            if let Some(old_task) = tab.active_request.take() {
                old_task.abort();
            }
            tab.request_generation
        };
        self.status = ui_text_with(
            &self.settings.ui_language,
            "Sending {method} {url}…",
            &[("{method}", &method), ("{url}", &request_url)],
        );

        enum RequestStreamUpdate {
            Complete {
                display: String,
                raw_body: String,
                status: String,
                contract: Option<api::ResponseContractReport>,
                response_url: url::Url,
                set_cookies: Vec<String>,
            },
            SseStart {
                status: String,
                status_reason: String,
                headers: String,
                elapsed_ms: u128,
                response_url: url::Url,
                set_cookies: Vec<String>,
            },
            SseChunk {
                events: Vec<api::SseEvent>,
                raw_delta: String,
                total_bytes: usize,
                elapsed_ms: u128,
                status: String,
                status_reason: String,
                headers: String,
            },
            SseDone {
                events: Vec<api::SseEvent>,
                status: String,
                status_reason: String,
                headers: String,
                total_bytes: usize,
                elapsed_ms: u128,
                truncated: bool,
            },
            Failed(String),
        }

        const TRY_IT_SSE_BYTE_LIMIT: usize = 4 * 1024 * 1024;
        const TRY_IT_SSE_EVENT_LIMIT: usize = 2000;

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<RequestStreamUpdate>();
        let op_for_contract = operation.clone();
        let schemas_for_contract = schemas;
        let request_task = self.runtime.spawn(async move {
            let started = Instant::now();
            let mut builder = client.request(request.method, request.url);
            for (name, value) in request.headers {
                builder = builder.header(name, value);
            }
            if let Some(bytes) = request.raw_body_bytes {
                builder = builder.body(bytes);
            } else if let Some(body) = request.body {
                builder = builder.body(body);
            }

            let response = match tokio::time::timeout(request_timeout, builder.send()).await {
                Ok(Ok(resp)) => resp,
                Ok(Err(error)) => {
                    let _ = tx.send(RequestStreamUpdate::Failed(format_reqwest_error(error)));
                    return;
                }
                Err(_) => {
                    let _ = tx.send(RequestStreamUpdate::Failed(format!(
                        "Request timed out after {}s",
                        request_timeout.as_secs()
                    )));
                    return;
                }
            };

            let status = response.status();
            let response_url = response.url().clone();
            let set_cookies: Vec<String> = response
                .headers()
                .get_all(reqwest::header::SET_COOKIE)
                .iter()
                .filter_map(|v| v.to_str().ok().map(str::to_string))
                .collect();
            let status_code = status.as_u16().to_string();
            let status_reason = status.canonical_reason().unwrap_or("Response").to_string();
            let content_type_header = response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let header_pairs: Vec<(String, String)> = response
                .headers()
                .iter()
                .filter(|(name, _)| {
                    !matches!(name.as_str(), "set-cookie" | "authorization" | "cookie")
                })
                .map(|(name, value)| {
                    (
                        name.to_string(),
                        value.to_str().unwrap_or("<non-text value>").to_string(),
                    )
                })
                .collect();
            let headers = header_pairs
                .iter()
                .map(|(name, value)| format!("{name}: {value}"))
                .collect::<Vec<_>>()
                .join("\n");

            if api::is_sse_content_type(content_type_header.as_deref()) {
                let _ = tx.send(RequestStreamUpdate::SseStart {
                    status: status_code.clone(),
                    status_reason: status_reason.clone(),
                    headers: headers.clone(),
                    elapsed_ms: started.elapsed().as_millis(),
                    response_url,
                    set_cookies,
                });
                let mut response = response;
                let mut parser = api::SseParser::new();
                let mut total_bytes = 0usize;
                let mut total_events = 0usize;
                let mut truncated = false;

                loop {
                    match response.chunk().await {
                        Ok(Some(chunk)) => {
                            let elapsed_ms = started.elapsed().as_millis();
                            let remaining = TRY_IT_SSE_BYTE_LIMIT.saturating_sub(total_bytes);
                            let slice = if chunk.len() > remaining {
                                truncated = true;
                                &chunk[..remaining]
                            } else {
                                &chunk[..]
                            };
                            total_bytes += slice.len();
                            let raw_delta = String::from_utf8_lossy(slice).into_owned();
                            let mut events = parser.feed(slice, elapsed_ms);
                            if total_events + events.len() > TRY_IT_SSE_EVENT_LIMIT {
                                let keep = TRY_IT_SSE_EVENT_LIMIT.saturating_sub(total_events);
                                events.truncate(keep);
                                truncated = true;
                            }
                            total_events += events.len();
                            if tx
                                .send(RequestStreamUpdate::SseChunk {
                                    events,
                                    raw_delta,
                                    total_bytes,
                                    elapsed_ms,
                                    status: status_code.clone(),
                                    status_reason: status_reason.clone(),
                                    headers: headers.clone(),
                                })
                                .is_err()
                            {
                                return;
                            }
                            if truncated {
                                break;
                            }
                        }
                        Ok(None) => {
                            let elapsed_ms = started.elapsed().as_millis();
                            let mut tail = parser.finish(elapsed_ms);
                            if total_events + tail.len() > TRY_IT_SSE_EVENT_LIMIT {
                                let keep = TRY_IT_SSE_EVENT_LIMIT.saturating_sub(total_events);
                                tail.truncate(keep);
                                truncated = true;
                            }
                            let _ = tx.send(RequestStreamUpdate::SseDone {
                                events: tail,
                                status: status_code,
                                status_reason,
                                headers,
                                total_bytes,
                                elapsed_ms,
                                truncated,
                            });
                            return;
                        }
                        Err(error) => {
                            let _ =
                                tx.send(RequestStreamUpdate::Failed(format_reqwest_error(error)));
                            return;
                        }
                    }
                }
                let _ = tx.send(RequestStreamUpdate::SseDone {
                    events: Vec::new(),
                    status: status_code,
                    status_reason,
                    headers,
                    total_bytes,
                    elapsed_ms: started.elapsed().as_millis(),
                    truncated,
                });
                return;
            }

            let read_result = tokio::time::timeout(
                request_timeout,
                read_bounded_response(response, TRY_IT_RESPONSE_LIMIT),
            )
            .await;
            let (body_bytes, truncated) = match read_result {
                Ok(Ok(pair)) => pair,
                Ok(Err(error)) => {
                    let _ = tx.send(RequestStreamUpdate::Failed(error));
                    return;
                }
                Err(_) => {
                    let _ = tx.send(RequestStreamUpdate::Failed(format!(
                        "Response body timed out after {}s",
                        request_timeout.as_secs()
                    )));
                    return;
                }
            };
            let duration = started.elapsed().as_millis();
            let body_size = body_bytes.len();
            let raw_body = String::from_utf8_lossy(&body_bytes).into_owned();
            let contract = if truncated {
                None
            } else {
                let mut report = api::validate_response_against_operation(
                    &op_for_contract,
                    &schemas_for_contract,
                    &status_code,
                    &header_pairs,
                    &raw_body,
                );
                crate::graphql::annotate_response_contract(
                    &mut report,
                    &op_for_contract,
                    &raw_body,
                );
                Some(report)
            };
            let mut raw_preserved = raw_body;
            if truncated {
                raw_preserved.push_str("\n… response truncated at 1 MiB …");
            }
            let body = serde_json::from_str::<serde_json::Value>(&raw_preserved)
                .ok()
                .and_then(|json| serde_json::to_string_pretty(&json).ok())
                .unwrap_or_else(|| raw_preserved.clone());
            let body_size_summary = if truncated {
                format!("at least {body_size} bytes")
            } else {
                format!("{body_size} bytes")
            };
            let display = format!(
                "HTTP {} {} · {} ms · {}\n{}\n\n{}",
                status_code, status_reason, duration, body_size_summary, headers, body
            );
            let _ = tx.send(RequestStreamUpdate::Complete {
                display,
                raw_body: raw_preserved,
                status: status_code,
                contract,
                response_url,
                set_cookies,
            });
        });
        self.request_tabs[tab_position].active_request = Some(request_task);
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
        let workspace = cx.entity();
        cx.spawn(async move |_, cx| {
            let mut history_recorded = false;
            while let Some(update) = rx.recv().await {
                let mut record_history_status: Option<String> = None;
                let mut retry_persisted_query = false;
                let updated = workspace.update(cx, |workspace, cx| {
                    let Some(tab_pos) = workspace
                        .request_tabs
                        .iter()
                        .position(|tab| tab.id == tab_id && tab.request_generation == generation)
                    else {
                        return false;
                    };
                    match update {
                        RequestStreamUpdate::Complete {
                            display,
                            raw_body,
                            status,
                            contract,
                            response_url,
                            set_cookies,
                        } => {
                            if !set_cookies.is_empty() {
                                let now = SystemTime::now()
                                    .duration_since(UNIX_EPOCH)
                                    .unwrap_or_default()
                                    .as_secs();
                                workspace
                                    .cookie_jar
                                    .store_from_headers(&response_url, &set_cookies, now);
                            }
                            let tab = &mut workspace.request_tabs[tab_pos];
                            tab.active_request = None;
                            tab.is_sse = false;
                            tab.sse_streaming = false;
                            tab.request_result = display;
                            tab.raw_response_body = raw_body;
                            tab.contract_report = contract;
                            if tab.persisted_query
                                && tab.persisted_query_fallback.is_some()
                                && crate::graphql::persisted_query_not_found(&tab.raw_response_body)
                            {
                                tab.persisted_query_retry = tab.persisted_query_fallback.take();
                                retry_persisted_query = true;
                            }
                            workspace.status = ui_text_with(
                                &workspace.settings.ui_language,
                                "Request completed with HTTP {status}",
                                &[("{status}", &status)],
                            );
                            record_history_status = Some(status);
                        }
                        RequestStreamUpdate::SseStart {
                            status,
                            status_reason,
                            headers,
                            elapsed_ms,
                            response_url,
                            set_cookies,
                        } => {
                            if !set_cookies.is_empty() {
                                let now = SystemTime::now()
                                    .duration_since(UNIX_EPOCH)
                                    .unwrap_or_default()
                                    .as_secs();
                                workspace
                                    .cookie_jar
                                    .store_from_headers(&response_url, &set_cookies, now);
                            }
                            let tab = &mut workspace.request_tabs[tab_pos];
                            tab.is_sse = true;
                            tab.sse_streaming = true;
                            tab.request_result = format!(
                                "HTTP {status} {status_reason} · {elapsed_ms} ms · Streaming…\n{headers}\n\n"
                            );
                            workspace.status = format!("Streaming SSE (HTTP {status})…");
                            record_history_status = Some(status);
                        }
                        RequestStreamUpdate::SseChunk {
                            events,
                            raw_delta,
                            total_bytes,
                            elapsed_ms,
                            status,
                            status_reason,
                            headers,
                        } => {
                            let tab = &mut workspace.request_tabs[tab_pos];
                            if is_graphql_subscription
                                && let Some(issue) = events.iter().find_map(|event| {
                                    crate::graphql::subscription_event_issue(&event.data)
                                })
                            {
                                tab.request_validation_message = issue;
                            }
                            tab.is_sse = true;
                            tab.sse_streaming = true;
                            tab.sse_events.extend(events);
                            tab.raw_response_body.push_str(&raw_delta);
                            tab.sse_bytes = total_bytes;
                            let count = tab.sse_events.len();
                            tab.request_result = format!(
                                "HTTP {status} {status_reason} · {elapsed_ms} ms · {total_bytes} bytes · {count} events\n{headers}\n\n{}",
                                tab.raw_response_body
                            );
                        }
                        RequestStreamUpdate::SseDone {
                            events,
                            status,
                            status_reason,
                            headers,
                            total_bytes,
                            elapsed_ms,
                            truncated,
                        } => {
                            let tab = &mut workspace.request_tabs[tab_pos];
                            tab.active_request = None;
                            tab.is_sse = true;
                            tab.sse_streaming = false;
                            tab.sse_events.extend(events);
                            tab.sse_bytes = total_bytes;
                            tab.sse_truncated = truncated;
                            let count = tab.sse_events.len();
                            tab.request_result = format!(
                                "HTTP {status} {status_reason} · {elapsed_ms} ms · {total_bytes} bytes · {count} events\n{headers}\n\n{}",
                                tab.raw_response_body
                            );
                            workspace.status = format!(
                                "SSE stream ended (HTTP {status}, {count} events)"
                            );
                        }
                        RequestStreamUpdate::Failed(error) => {
                            let tab = &mut workspace.request_tabs[tab_pos];
                            tab.active_request = None;
                            if tab.is_sse && !tab.sse_events.is_empty() {
                                tab.sse_streaming = false;
                                workspace.status = format!("SSE stream interrupted: {error}");
                            } else {
                                tab.sse_streaming = false;
                                tab.request_result = ui_text_with(
                                    &workspace.settings.ui_language,
                                    "Request failed: {error}",
                                    &[("{error}", &error)],
                                );
                                tab.contract_report = None;
                                workspace.status =
                                    ui_text(&workspace.settings.ui_language, "Request failed");
                            }
                        }
                    }
                    if let Some(status) = record_history_status.take()
                        && !history_recorded
                    {
                        history_recorded = true;
                        let timestamp = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_secs();
                        workspace.request_history.insert(
                            0,
                            RequestHistoryEntry {
                                method: method.clone(),
                                url: request_url.clone(),
                                status,
                                timestamp,
                                operation_path: operation_path.clone(),
                                server_url: safe_server_url.clone(),
                                content_type: history_content_type.clone(),
                                query_params: safe_query.clone(),
                                headers: safe_headers.clone(),
                                body_preview: safe_body_preview.clone(),
                            },
                        );
                        workspace.request_history.truncate(100);
                        save_request_history(&workspace.request_history);
                    }
                    cx.notify();
                    true
                });
                if retry_persisted_query {
                    workspace.update(cx, |workspace, cx| workspace.send_request_tab(tab_id, cx));
                }
                if !updated {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// Deadline for a gRPC call: the tab's override or the configured timeout.
    fn grpc_deadline(&self, tab_position: usize, cx: &Context<Self>) -> Duration {
        let seconds = self.request_tabs[tab_position]
            .grpc
            .as_ref()
            .and_then(|grpc| {
                grpc.deadline_input
                    .read(cx)
                    .value()
                    .trim()
                    .parse::<u64>()
                    .ok()
            })
            .filter(|seconds| *seconds > 0)
            .unwrap_or(self.settings.request_timeout_seconds);
        Duration::from_secs(seconds)
    }

    /// Records a completed gRPC call in the request history.
    fn record_grpc_history(
        &mut self,
        method_path: &str,
        target: &str,
        status: &str,
        metadata: &[(String, String)],
        body: &str,
    ) {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let safe_headers = metadata
            .iter()
            .filter(|(name, _)| {
                let lower = name.to_ascii_lowercase();
                !lower.contains("auth")
                    && !lower.contains("token")
                    && !lower.contains("key")
                    && !lower.contains("secret")
                    && !lower.contains("cookie")
            })
            .cloned()
            .collect();
        let body_preview = api::redact_json_body(body)
            .unwrap_or_default()
            .chars()
            .take(2048)
            .collect::<String>();
        let safe_target = if target.contains("://") {
            api::safe_url_for_display(target)
        } else {
            api::safe_url_for_display(&format!("grpc://{target}"))
        };
        self.request_history.insert(
            0,
            RequestHistoryEntry {
                method: "GRPC".to_string(),
                url: format!("{safe_target}/{}", method_path.trim_start_matches('/')),
                status: status.to_string(),
                timestamp,
                operation_path: method_path.to_string(),
                server_url: safe_target,
                content_type: "application/grpc".to_string(),
                query_params: Vec::new(),
                headers: safe_headers,
                body_preview,
            },
        );
        self.request_history.truncate(100);
        save_request_history(&self.request_history);
    }

    /// Sends a unary gRPC request for a tab whose operation came from a `.proto` document.
    pub(super) fn send_grpc_request_tab(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        let Some(tab_position) = self.request_tabs.iter().position(|tab| tab.id == tab_id) else {
            return;
        };
        let resolved = self.request_tab_operation(&self.request_tabs[tab_position]);
        let Some((_, operation, _)) = resolved else {
            let msg = ui_text(
                &self.settings.ui_language,
                "This operation is no longer in the document. Close this tab and reopen Try it out.",
            );
            self.request_tabs[tab_position].request_validation_message = msg.clone();
            self.request_validation_message = msg;
            cx.notify();
            return;
        };
        let Some(grpc_meta) = operation.grpc.clone() else {
            return;
        };
        let document_id = self.request_tabs[tab_position].document_id;
        let env_vars = self.active_env_variables();

        let method = self
            .documents
            .iter()
            .find(|document| document.id == document_id)
            .and_then(|document| document.proto_model.as_ref())
            .and_then(|model| {
                let (service_name, method_name) = grpc_meta.method_path.split_once('/')?;
                model
                    .pool
                    .get_service_by_name(service_name)?
                    .methods()
                    .find(|method| method.name() == method_name)
            });
        let Some(method) = method else {
            let msg = ui_text(
                &self.settings.ui_language,
                "The gRPC method is no longer in the document. Close this tab and reopen Try it out.",
            );
            self.request_tabs[tab_position].request_validation_message = msg.clone();
            self.request_validation_message = msg;
            cx.notify();
            return;
        };

        let (body_text, server_text, metadata_rows, auth_mode, auth_name, bearer_value) = {
            let tab = &self.request_tabs[tab_position];
            (
                api::substitute_env_vars(&tab.body_input.read(cx).value(), &env_vars),
                api::substitute_env_vars(&tab.server_input.read(cx).value(), &env_vars),
                tab.headers
                    .iter()
                    .filter(|row| row.enabled)
                    .filter_map(|row| {
                        let name = row.name_input.read(cx).value().trim().to_string();
                        (!name.is_empty()).then(|| {
                            (
                                name,
                                api::substitute_env_vars(
                                    &row.value_input.read(cx).value(),
                                    &env_vars,
                                ),
                            )
                        })
                    })
                    .collect::<Vec<_>>(),
                tab.auth_mode.clone(),
                tab.auth_name_input.read(cx).value().trim().to_string(),
                api::substitute_env_vars(&tab.bearer_input.read(cx).value(), &env_vars),
            )
        };

        let message = match proto::message_from_json(method.input(), &body_text) {
            Ok(message) => message,
            Err(error) => {
                let msg = ui_text_with(
                    &self.settings.ui_language,
                    "Request message is not valid: {error}",
                    &[("{error}", &error)],
                );
                self.request_tabs[tab_position].request_validation_message = msg.clone();
                self.request_validation_message = msg;
                cx.notify();
                return;
            }
        };

        // A client/bidi stream that is already open accepts more messages.
        if let Some(sender) = self.request_tabs[tab_position]
            .grpc
            .as_ref()
            .and_then(|grpc| grpc.outgoing.clone())
        {
            let tab = &mut self.request_tabs[tab_position];
            if sender.send(message).is_ok() {
                if let Some(grpc) = tab.grpc.as_mut() {
                    grpc.sent_messages += 1;
                    let count = grpc.sent_messages;
                    tab.request_result.push_str("\n\n");
                    tab.request_result.push_str(&ui_text_with(
                        &self.settings.ui_language,
                        "→ sent message {count}",
                        &[("{count}", &count.to_string())],
                    ));
                }
            } else if let Some(grpc) = tab.grpc.as_mut() {
                grpc.outgoing = None;
            }
            cx.notify();
            return;
        }

        let target = match grpc::parse_target(&server_text) {
            Ok(target) => target,
            Err(error) => {
                self.request_tabs[tab_position].request_validation_message = error.clone();
                self.request_validation_message = error;
                cx.notify();
                return;
            }
        };

        let mut metadata = metadata_rows;
        match auth_mode_value(&auth_mode) {
            "bearer" if !bearer_value.is_empty() => metadata.push((
                "authorization".to_string(),
                format!("Bearer {bearer_value}"),
            )),
            "basic" if !bearer_value.is_empty() => {
                use base64::Engine as _;
                metadata.push((
                    "authorization".to_string(),
                    format!(
                        "Basic {}",
                        base64::engine::general_purpose::STANDARD.encode(bearer_value.as_bytes())
                    ),
                ));
            }
            "header" if !bearer_value.is_empty() => metadata.push((
                if auth_name.is_empty() {
                    "x-api-key".to_string()
                } else {
                    auth_name
                },
                bearer_value,
            )),
            _ => {}
        }

        let client_streaming = method.is_client_streaming();
        let server_streaming = method.is_server_streaming();
        let method_is_streaming = client_streaming || server_streaming;
        let generation = {
            let tab = &mut self.request_tabs[tab_position];
            tab.request_validation_message.clear();
            tab.request_result = ui_text(
                &self.settings.ui_language,
                if method_is_streaming {
                    "Starting gRPC stream…"
                } else {
                    "Waiting for server response…"
                },
            );
            tab.raw_response_body.clear();
            tab.json_tree_state.clear();
            tab.contract_report = None;
            tab.response_section = RequestResponseSection::Response;
            tab.request_generation += 1;
            if let Some(old_task) = tab.active_request.take() {
                old_task.abort();
            }
            if let Some(grpc) = tab.grpc.as_mut() {
                grpc.outgoing = None;
                grpc.received_messages = 0;
                grpc.outcome = None;
            }
            tab.request_generation
        };
        let authority = target.authority.clone();
        self.status = ui_text_with(
            &self.settings.ui_language,
            "Sending gRPC request to {target}…",
            &[("{target}", &authority)],
        );
        if method_is_streaming {
            self.start_grpc_stream(
                tab_id,
                tab_position,
                method,
                message,
                target,
                metadata,
                generation,
                client_streaming,
                server_streaming,
                cx,
            );
            return;
        }
        let deadline = self.grpc_deadline(tab_position, cx);
        let history_method_path = grpc_meta.method_path.clone();
        let history_target = authority.clone();
        let history_metadata = metadata.clone();
        let history_body = body_text.clone();
        let (tx, mut rx) =
            tokio::sync::mpsc::unbounded_channel::<Result<grpc::GrpcOutcome, String>>();
        let request_task = self.runtime.spawn(async move {
            let result = async {
                let channel = grpc::connect(&target).await?;
                Ok::<_, String>(
                    grpc::call_unary(channel, method, message, metadata, Some(deadline)).await,
                )
            }
            .await;
            let _ = tx.send(result);
        });
        self.request_tabs[tab_position].active_request = Some(request_task);

        let workspace = cx.entity();
        cx.spawn(async move |_, cx| {
            if let Some(result) = rx.recv().await {
                workspace.update(cx, |workspace, cx| {
                    let Some(tab_position) = workspace
                        .request_tabs
                        .iter()
                        .position(|tab| tab.id == tab_id && tab.request_generation == generation)
                    else {
                        return;
                    };
                    let (status_line, is_ok) = match &result {
                        Ok(outcome) => (
                            format!("{} {}", outcome.status_code, outcome.status_name),
                            outcome.is_ok(),
                        ),
                        Err(_) => ("error".to_string(), false),
                    };
                    {
                        let tab = &mut workspace.request_tabs[tab_position];
                        tab.active_request = None;
                        match result {
                            Ok(outcome) => {
                                tab.request_result = format_grpc_outcome(&outcome);
                                tab.raw_response_body = outcome
                                    .messages
                                    .iter()
                                    .filter_map(|message| proto::message_to_json(message).ok())
                                    .collect::<Vec<_>>()
                                    .join("\n\n");
                                if let Some(grpc) = tab.grpc.as_mut() {
                                    grpc.outcome = Some(outcome);
                                }
                            }
                            Err(error) => {
                                tab.request_result = ui_text_with(
                                    &workspace.settings.ui_language,
                                    "Request failed: {error}",
                                    &[("{error}", &error)],
                                );
                            }
                        }
                    }
                    workspace.record_grpc_history(
                        &history_method_path,
                        &history_target,
                        &status_line,
                        &history_metadata,
                        &history_body,
                    );
                    workspace.status = if is_ok {
                        ui_text_with(
                            &workspace.settings.ui_language,
                            "gRPC request completed with status {status}",
                            &[("{status}", &status_line)],
                        )
                    } else {
                        ui_text_with(
                            &workspace.settings.ui_language,
                            "gRPC request failed with status {status}",
                            &[("{status}", &status_line)],
                        )
                    };
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// Starts a streaming gRPC call and forwards messages into the request tab.
    #[allow(clippy::too_many_arguments)]
    fn start_grpc_stream(
        &mut self,
        tab_id: u64,
        tab_position: usize,
        method: prost_reflect::MethodDescriptor,
        message: prost_reflect::DynamicMessage,
        target: grpc::GrpcTarget,
        metadata: Vec<(String, String)>,
        generation: u64,
        client_streaming: bool,
        server_streaming: bool,
        cx: &mut Context<Self>,
    ) {
        let history_method_path =
            format!("{}/{}", method.parent_service().full_name(), method.name());
        let history_target = target.authority.clone();
        let history_metadata = metadata.clone();
        let history_body = proto::message_to_json(&message).unwrap_or_default();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<GrpcStreamUpdate>();
        let (out_tx, out_rx) =
            tokio::sync::mpsc::unbounded_channel::<prost_reflect::DynamicMessage>();
        if client_streaming {
            let _ = out_tx.send(message.clone());
            if let Some(grpc) = self.request_tabs[tab_position].grpc.as_mut() {
                grpc.outgoing = Some(out_tx);
                grpc.sent_messages = 1;
            }
        }
        let deadline = self.grpc_deadline(tab_position, cx);
        let request_task = self.runtime.spawn(async move {
            let started = Instant::now();
            let channel = match grpc::connect(&target).await {
                Ok(channel) => channel,
                Err(error) => {
                    let _ = tx.send(GrpcStreamUpdate::Finished {
                        error: Some(error),
                        elapsed: started.elapsed(),
                    });
                    return;
                }
            };
            if client_streaming {
                let outgoing = tokio_stream::wrappers::UnboundedReceiverStream::new(out_rx);
                if server_streaming {
                    match grpc::call_streaming(channel, method, outgoing, metadata, Some(deadline))
                        .await
                    {
                        Ok(stream) => forward_grpc_stream(stream, tx, started).await,
                        Err(error) => {
                            let _ = tx.send(GrpcStreamUpdate::Finished {
                                error: Some(error),
                                elapsed: started.elapsed(),
                            });
                        }
                    }
                } else {
                    match grpc::call_client_streaming(
                        channel,
                        method,
                        outgoing,
                        metadata,
                        Some(deadline),
                    )
                    .await
                    {
                        Ok(message) => {
                            let _ = tx.send(GrpcStreamUpdate::Message(message));
                            let _ = tx.send(GrpcStreamUpdate::Finished {
                                error: None,
                                elapsed: started.elapsed(),
                            });
                        }
                        Err(error) => {
                            let _ = tx.send(GrpcStreamUpdate::Finished {
                                error: Some(error),
                                elapsed: started.elapsed(),
                            });
                        }
                    }
                }
            } else {
                match grpc::call_server_streaming(
                    channel,
                    method,
                    message,
                    metadata,
                    Some(deadline),
                )
                .await
                {
                    Ok(stream) => forward_grpc_stream(stream, tx, started).await,
                    Err(error) => {
                        let _ = tx.send(GrpcStreamUpdate::Finished {
                            error: Some(error),
                            elapsed: started.elapsed(),
                        });
                    }
                }
            }
        });
        self.request_tabs[tab_position].active_request = Some(request_task);

        let workspace = cx.entity();
        cx.spawn(async move |_, cx| {
            while let Some(update) = rx.recv().await {
                let mut finished_status: Option<String> = None;
                let updated = workspace.update(cx, |workspace, cx| {
                    let Some(tab) = workspace
                        .request_tabs
                        .iter_mut()
                        .find(|tab| tab.id == tab_id && tab.request_generation == generation)
                    else {
                        return false;
                    };
                    match update {
                        GrpcStreamUpdate::Message(message) => {
                            const MAX_GRPC_STREAM_BYTES: usize = 4 * 1024 * 1024;
                            let json = proto::message_to_json(&message).unwrap_or_else(|error| {
                                format!("<could not render message: {error}>")
                            });
                            if tab.raw_response_body.len() + json.len() + 2 <= MAX_GRPC_STREAM_BYTES
                            {
                                tab.raw_response_body.push_str(&json);
                                tab.raw_response_body.push_str("\n\n");
                            } else if !tab.sse_truncated {
                                tab.sse_truncated = true;
                                tab.raw_response_body
                                    .push_str("… [stream preview truncated at 4 MiB] …\n\n");
                            }
                            let received = if let Some(grpc) = tab.grpc.as_mut() {
                                grpc.received_messages += 1;
                                grpc.received_messages
                            } else {
                                0
                            };
                            tab.request_result = format!(
                                "{}\n\n{}",
                                ui_text_with(
                                    &workspace.settings.ui_language,
                                    "GRPC stream · {count} message(s) received",
                                    &[("{count}", &received.to_string())],
                                ),
                                tab.raw_response_body.trim_end()
                            );
                        }
                        GrpcStreamUpdate::Finished { error, elapsed } => {
                            tab.active_request = None;
                            if let Some(grpc) = tab.grpc.as_mut() {
                                grpc.outgoing = None;
                            }
                            finished_status = Some(match &error {
                                Some(error) => format!("stream error: {error}"),
                                None => "0 OK".to_string(),
                            });
                            match error {
                                Some(error) => {
                                    tab.request_result.push_str("\n\n");
                                    tab.request_result.push_str(&ui_text_with(
                                        &workspace.settings.ui_language,
                                        "Stream ended after {ms} ms: {error}",
                                        &[
                                            ("{ms}", &elapsed.as_millis().to_string()),
                                            ("{error}", &error),
                                        ],
                                    ));
                                    workspace.status = ui_text_with(
                                        &workspace.settings.ui_language,
                                        "gRPC stream ended: {error}",
                                        &[("{error}", &error)],
                                    );
                                }
                                None => {
                                    tab.request_result.push_str("\n\n");
                                    tab.request_result.push_str(&ui_text_with(
                                        &workspace.settings.ui_language,
                                        "Stream completed in {ms} ms",
                                        &[("{ms}", &elapsed.as_millis().to_string())],
                                    ));
                                    workspace.status = ui_text(
                                        &workspace.settings.ui_language,
                                        "gRPC stream completed",
                                    );
                                }
                            }
                        }
                    }
                    cx.notify();
                    true
                });
                if let Some(status) = finished_status {
                    workspace.update(cx, |workspace, _| {
                        workspace.record_grpc_history(
                            &history_method_path,
                            &history_target,
                            &status,
                            &history_metadata,
                            &history_body,
                        );
                    });
                }
                if !updated {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// Stages the current editor message for the next batch on a client/bidi stream.
    pub(super) fn queue_grpc_message(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        let Some(tab_position) = self.request_tabs.iter().position(|tab| tab.id == tab_id) else {
            return;
        };
        let Some(descriptor) = self
            .documents
            .iter()
            .find(|document| document.id == self.request_tabs[tab_position].document_id)
            .and_then(|document| document.proto_model.as_ref())
            .and_then(|model| {
                model.message(&self.request_tabs[tab_position].grpc.as_ref()?.input_type)
            })
        else {
            return;
        };
        let body = self.request_tabs[tab_position]
            .body_input
            .read(cx)
            .value()
            .to_string();
        match proto::message_from_json(descriptor, &body) {
            Ok(_) => {
                let trimmed = body.trim().to_string();
                if let Some(grpc) = self.request_tabs[tab_position].grpc.as_mut() {
                    grpc.queued_messages.push(trimmed);
                }
            }
            Err(error) => {
                self.request_tabs[tab_position].request_validation_message = ui_text_with(
                    &self.settings.ui_language,
                    "Request message is not valid: {error}",
                    &[("{error}", &error)],
                );
            }
        }
        cx.notify();
    }

    pub(super) fn remove_queued_grpc_message(
        &mut self,
        tab_id: u64,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
            && let Some(grpc) = tab.grpc.as_mut()
            && index < grpc.queued_messages.len()
        {
            grpc.queued_messages.remove(index);
        }
        cx.notify();
    }

    /// Sends every staged message on the open stream, in order.
    pub(super) fn send_queued_grpc_messages(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        let Some(tab_position) = self.request_tabs.iter().position(|tab| tab.id == tab_id) else {
            return;
        };
        let Some(sender) = self.request_tabs[tab_position]
            .grpc
            .as_ref()
            .and_then(|grpc| grpc.outgoing.clone())
        else {
            return;
        };
        let Some(descriptor) = self
            .documents
            .iter()
            .find(|document| document.id == self.request_tabs[tab_position].document_id)
            .and_then(|document| document.proto_model.as_ref())
            .and_then(|model| {
                model.message(&self.request_tabs[tab_position].grpc.as_ref()?.input_type)
            })
        else {
            return;
        };
        let queued = self.request_tabs[tab_position]
            .grpc
            .as_ref()
            .map(|grpc| grpc.queued_messages.clone())
            .unwrap_or_default();
        let mut sent = 0;
        for body in &queued {
            let Ok(message) = proto::message_from_json(descriptor.clone(), body) else {
                break;
            };
            if sender.send(message).is_err() {
                break;
            }
            sent += 1;
        }
        if sent == 0 {
            return;
        }
        let tab = &mut self.request_tabs[tab_position];
        if let Some(grpc) = tab.grpc.as_mut() {
            grpc.queued_messages.drain(..sent);
            grpc.sent_messages += sent;
            let total = grpc.sent_messages;
            tab.request_result.push_str("\n\n");
            tab.request_result.push_str(&ui_text_with(
                &self.settings.ui_language,
                "→ sent {sent} queued message(s) · {total} total",
                &[
                    ("{sent}", &sent.to_string()),
                    ("{total}", &total.to_string()),
                ],
            ));
        }
        cx.notify();
    }

    /// Ends the request side of an open client/bidi stream so the server can finish.
    pub(super) fn complete_grpc_stream(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
            if let Some(grpc) = tab.grpc.as_mut() {
                grpc.outgoing = None;
            }
            tab.request_result.push_str("\n\n");
            tab.request_result.push_str(&ui_text(
                &self.settings.ui_language,
                "→ stream input completed",
            ));
        }
        cx.notify();
    }

    pub(super) fn cancel_request_tab(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id)
            && let Some(task) = tab.active_request.take()
        {
            task.abort();
            tab.request_generation += 1;
            if let Some(grpc) = tab.grpc.as_mut() {
                grpc.outgoing = None;
            }
            if tab.sse_streaming {
                tab.sse_streaming = false;
                let count = tab.sse_events.len();
                self.status = format!("SSE stream stopped ({count} events received)");
            } else {
                let canceled = ui_text(&self.settings.ui_language, "Request canceled");
                tab.request_result = canceled.clone();
                tab.raw_response_body.clear();
                tab.contract_report = None;
                self.status = canceled;
            }
            cx.notify();
        }
    }

    pub(super) fn live_request_snippets_for_tab(
        &self,
        tab_id: u64,
        cx: &App,
    ) -> Vec<(&'static str, String)> {
        let Some(tab) = self.request_tabs.iter().find(|tab| tab.id == tab_id) else {
            return Vec::new();
        };
        if let Some(grpc) = &tab.grpc {
            let target = tab.server_input.read(cx).value().trim().to_string();
            let target = if target.is_empty() {
                "<host:port>".to_string()
            } else {
                target
            };
            let plaintext = if target.starts_with("https://") || target.starts_with("grpcs://") {
                ""
            } else {
                "-plaintext "
            };
            let body = tab.body_input.read(cx).value().replace('\'', "'\\''");
            return vec![(
                "grpcurl",
                format!(
                    "grpcurl {plaintext}-d '{body}' {target} {}",
                    grpc.method_path
                ),
            )];
        }
        let Some(document) = self.documents.iter().find(|doc| doc.id == tab.document_id) else {
            return Vec::new();
        };
        let Some(operation) = document.operations.get(tab.operation_index) else {
            return Vec::new();
        };
        let env_vars = self.active_env_variables();
        let server_var_overrides: HashMap<String, String> = tab
            .server_var_inputs
            .iter()
            .map(|(name, input)| (name.clone(), input.read(cx).value().trim().to_string()))
            .collect();
        let server_override = tab.server_input.read(cx).value().trim().to_string();
        let documented_server = operation
            .server_infos
            .first()
            .or_else(|| {
                document
                    .api_info
                    .as_ref()
                    .and_then(|info| info.server_infos.first())
            })
            .map(|info| info.resolve(&server_var_overrides))
            .or_else(|| operation.servers.first().cloned())
            .or_else(|| {
                document
                    .api_info
                    .as_ref()
                    .and_then(|info| info.servers.first())
                    .cloned()
            })
            .unwrap_or_default();
        let mut base_server = if server_override.is_empty() {
            documented_server
        } else {
            let mut resolved = server_override;
            for (name, value) in &server_var_overrides {
                if !value.is_empty() {
                    resolved = resolved.replace(&format!("{{{name}}}"), value);
                }
            }
            resolved
        };
        base_server = api::substitute_env_vars(&base_server, &env_vars);
        let mut values = serde_json::Map::new();
        let mut custom_query = Vec::new();
        for row in &tab.params {
            if !row.enabled {
                continue;
            }
            let val = api::substitute_env_vars(&row.value_input.read(cx).value(), &env_vars);
            if row.custom {
                let name = row
                    .name_input
                    .as_ref()
                    .map(|input| input.read(cx).value().trim().to_string())
                    .unwrap_or_default();
                if !name.is_empty() {
                    custom_query.push((name, val));
                }
            } else if !val.trim().is_empty() {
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
                    request_parameter_value(&schema, &val),
                );
            }
        }
        let parameter_values = serde_json::Value::Object(values).to_string();
        let mut custom_headers = Vec::new();
        for row in &tab.headers {
            if !row.enabled {
                continue;
            }
            let name = row.name_input.read(cx).value().trim().to_string();
            let value = api::substitute_env_vars(&row.value_input.read(cx).value(), &env_vars);
            if !name.is_empty() {
                custom_headers.push((name, value));
            }
        }
        if crate::graphql::is_subscription_operation(operation)
            && !custom_headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
        {
            custom_headers.push(("Accept".to_string(), "text/event-stream".to_string()));
        }
        let mut body = api::substitute_env_vars(&tab.body_input.read(cx).value(), &env_vars);
        if let Some(variables_input) = &tab.variables_input
            && let Ok(merged) =
                crate::graphql::merge_variables(&body, &variables_input.read(cx).value())
        {
            body = merged;
        }
        let mut graphql_get = false;
        if crate::graphql::is_graphql_operation(operation) {
            body = crate::graphql::merge_argument_values(&body, &parameter_values);
            if tab.persisted_query
                && let Ok(request) = crate::graphql::persisted_query_request(&body)
            {
                body = request.hash_only;
            }
            if tab.graphql_method.eq_ignore_ascii_case("get")
                && let Ok(url) = crate::graphql::get_request_url(&base_server, &body)
            {
                base_server = url;
                body.clear();
                graphql_get = true;
            }
        }
        let auth_name = api::substitute_env_vars(&tab.auth_name_input.read(cx).value(), &env_vars);
        let secret = api::substitute_env_vars(&tab.bearer_input.read(cx).value(), &env_vars);
        let auth = match tab.auth_mode.as_str() {
            "bearer" => AuthInput::Bearer(&secret),
            "basic" => AuthInput::Basic(&secret),
            location @ ("header" | "query" | "cookie") => AuthInput::ApiKey {
                location,
                name: &auth_name,
                value: &secret,
            },
            _ => AuthInput::None,
        };
        let content_type = selected_request_content_type(operation, &tab.content_type);
        let mut request_operation = operation.clone();
        if crate::graphql::is_graphql_operation(&request_operation) {
            request_operation.path.clear();
            if graphql_get {
                request_operation.method = "GET".to_string();
                request_operation.request_body = None;
            }
        }
        match api::build_request_with_extras(
            &request_operation,
            &base_server,
            &parameter_values,
            &body,
            &content_type,
            auth,
            RequestExtras {
                query: &custom_query,
                headers: &custom_headers,
            },
        ) {
            Ok(built) => api::request_snippets(&built),
            Err(_) => tab.request_snippets.clone(),
        }
    }

    pub(super) fn fetch_oauth2_token(
        &mut self,
        tab_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .request_tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .is_none_or(|tab| tab.oauth_fetching)
        {
            return;
        }
        let env_vars = self.active_env_variables();
        let Some((token_url_raw, client_id, client_secret, scope)) = self
            .request_tabs
            .iter_mut()
            .find(|tab| tab.id == tab_id)
            .map(|tab| {
                let token_url = api::substitute_env_vars(
                    tab.oauth_token_url_input.read(cx).value().trim(),
                    &env_vars,
                );
                let client_id = api::substitute_env_vars(
                    tab.oauth_client_id_input.read(cx).value().trim(),
                    &env_vars,
                );
                let client_secret = api::substitute_env_vars(
                    &tab.oauth_client_secret_input.read(cx).value(),
                    &env_vars,
                );
                let scope = api::substitute_env_vars(
                    tab.oauth_scope_input.read(cx).value().trim(),
                    &env_vars,
                );
                (token_url, client_id, client_secret, scope)
            })
        else {
            return;
        };

        let Ok(parsed_url) = url::Url::parse(&token_url_raw) else {
            if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
                tab.oauth_feedback = Some((true, "Enter a valid HTTP(S) token URL".to_string()));
            }
            cx.notify();
            return;
        };
        if !matches!(parsed_url.scheme(), "http" | "https") {
            if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
                tab.oauth_feedback =
                    Some((true, "Token URL must use http:// or https://".to_string()));
            }
            cx.notify();
            return;
        }
        if client_id.is_empty() {
            if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
                tab.oauth_feedback = Some((true, "Client ID is required".to_string()));
            }
            cx.notify();
            return;
        }

        if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
            tab.oauth_fetching = true;
            tab.oauth_feedback = None;
        }
        self.status = "Fetching OAuth2 access token…".to_string();
        cx.notify();

        let client = self.http_client_for_url(&parsed_url);
        let form_body = {
            let mut form_serializer = url::form_urlencoded::Serializer::new(String::new());
            form_serializer.append_pair("grant_type", "client_credentials");
            form_serializer.append_pair("client_id", &client_id);
            if !client_secret.is_empty() {
                form_serializer.append_pair("client_secret", &client_secret);
            }
            if !scope.is_empty() {
                form_serializer.append_pair("scope", &scope);
            }
            form_serializer.finish()
        };
        let (sender, receiver) = tokio::sync::oneshot::channel();
        self.runtime.spawn(async move {
            let result = async {
                let resp = client
                    .post(parsed_url)
                    .header("content-type", "application/x-www-form-urlencoded")
                    .header("accept", "application/json")
                    .body(form_body)
                    .send()
                    .await
                    .map_err(format_reqwest_error)?;
                let status = resp.status();
                let (bytes, _) = read_bounded_response(resp, 256 * 1024).await?;
                let json: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| {
                    format!(
                        "Token endpoint did not return JSON (HTTP {}): {e}",
                        status.as_u16()
                    )
                })?;
                if !status.is_success() {
                    let err_msg = json
                        .get("error_description")
                        .or_else(|| json.get("error"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("Token request rejected");
                    return Err(format!("HTTP {}: {err_msg}", status.as_u16()));
                }
                let access_token = json
                    .get("access_token")
                    .and_then(serde_json::Value::as_str)
                    .filter(|t| !t.is_empty())
                    .ok_or_else(|| "Response JSON did not contain `access_token`".to_string())?
                    .to_string();
                let expires = json.get("expires_in").and_then(serde_json::Value::as_u64);
                Ok::<_, String>((access_token, expires))
            }
            .await;
            let _ = sender.send(result);
        });

        let workspace = cx.entity();
        cx.spawn_in(window, async move |_, cx| {
            if let Ok(result) = receiver.await {
                let _ = workspace.update_in(cx, |workspace, window, cx| {
                    match result {
                        Ok((token, expires)) => {
                            let (bearer_input, auth_name_input) = {
                                let Some(tab) = workspace
                                    .request_tabs
                                    .iter_mut()
                                    .find(|tab| tab.id == tab_id)
                                else {
                                    return;
                                };
                                tab.oauth_fetching = false;
                                tab.auth_mode = "bearer".to_string();
                                tab.oauth_feedback = Some((
                                    false,
                                    match expires {
                                        Some(secs) => {
                                            format!("Access token applied (expires in {secs}s)")
                                        }
                                        None => "Access token applied to Bearer auth".to_string(),
                                    },
                                ));
                                (tab.bearer_input.clone(), tab.auth_name_input.clone())
                            };
                            let (cred_ph, name_ph) = auth_field_placeholders("bearer");
                            bearer_input.update(cx, |state, cx| {
                                state.set_value(token, window, cx);
                                state.set_placeholder(cred_ph, window, cx);
                            });
                            auth_name_input.update(cx, |state, cx| {
                                state.set_placeholder(name_ph, window, cx);
                            });
                            workspace.status =
                                "OAuth2 access token fetched and applied".to_string();
                        }
                        Err(error) => {
                            if let Some(tab) = workspace
                                .request_tabs
                                .iter_mut()
                                .find(|tab| tab.id == tab_id)
                            {
                                tab.oauth_fetching = false;
                                tab.oauth_feedback = Some((true, error));
                            }
                            workspace.status = "OAuth2 token request failed".to_string();
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn replay_history_entry(
        &mut self,
        entry: &RequestHistoryEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let found = self.active().and_then(|document| {
            document
                .operations
                .iter()
                .position(|operation| {
                    operation.method == entry.method && operation.path == entry.operation_path
                })
                .map(|index| (document.id, index))
        });
        let Some((document_id, index)) = found else {
            self.status = ui_text(
                &self.settings.ui_language,
                "The saved operation is no longer in this document",
            );
            cx.notify();
            return;
        };
        self.preview_section = PreviewSection::Endpoints;
        self.open_request_tab(document_id, index, window, cx);
        let Some(tab_id) = self.active_request_tab else {
            return;
        };
        if !entry.server_url.is_empty()
            && !entry.server_url.contains("<invalid URL>")
            && let Some(input) = self
                .request_tabs
                .iter()
                .find(|tab| tab.id == tab_id)
                .map(|tab| tab.server_input.clone())
        {
            let url_val = entry.server_url.clone();
            input.update(cx, |state, cx| state.set_value(url_val, window, cx));
        }
        if !entry.content_type.is_empty() {
            self.set_request_tab_content_type(tab_id, &entry.content_type, window, cx);
        }
        if !entry.body_preview.is_empty()
            && let Some(body_input) = self
                .request_tabs
                .iter()
                .find(|tab| tab.id == tab_id)
                .map(|tab| tab.body_input.clone())
        {
            let body_val = entry.body_preview.clone();
            body_input.update(cx, |state, cx| state.set_value(body_val, window, cx));
        }
        for (q_name, q_val) in &entry.query_params {
            let name_input = cx.new(|cx| InputState::new(window, cx).default_value(q_name.clone()));
            let value_input = cx.new(|cx| InputState::new(window, cx).default_value(q_val.clone()));
            if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
                let already = tab.params.iter().any(|row| {
                    row.custom
                        && row
                            .name_input
                            .as_ref()
                            .is_some_and(|i| i.read(cx).value().trim() == q_name)
                });
                if !already {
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
            }
        }
        for (h_name, h_val) in &entry.headers {
            let name_input = cx.new(|cx| InputState::new(window, cx).default_value(h_name.clone()));
            let value_input = cx.new(|cx| InputState::new(window, cx).default_value(h_val.clone()));
            if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
                let already = tab.headers.iter().any(|row| {
                    row.name_input
                        .read(cx)
                        .value()
                        .trim()
                        .eq_ignore_ascii_case(h_name)
                });
                if !already {
                    observe_request_input(&name_input, cx, &mut tab._subscriptions);
                    observe_request_input(&value_input, cx, &mut tab._subscriptions);
                    tab.headers.push(RequestHeaderRow {
                        name_input,
                        value_input,
                        enabled: true,
                    });
                }
            }
        }
        self.status = format!(
            "Restored {} {} · review inputs before sending",
            entry.method, entry.url
        );
        cx.notify();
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

    pub(super) fn set_request_content_type(
        &mut self,
        content_type: String,
        cx: &mut Context<Self>,
    ) {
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
        let example =
            api::format_example_for_media_type(content_type, &example, media.get("schema"));
        self.body_input.update(cx, |state, cx| {
            state.set_value(example, window, cx);
        });
    }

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

/// Updates forwarded from a streaming gRPC call to the request tab.
enum GrpcStreamUpdate {
    Message(prost_reflect::DynamicMessage),
    Finished {
        error: Option<String>,
        elapsed: Duration,
    },
}

/// Drains a decoded response stream into the tab's update channel.
async fn forward_grpc_stream(
    mut stream: tonic::Streaming<prost_reflect::DynamicMessage>,
    tx: tokio::sync::mpsc::UnboundedSender<GrpcStreamUpdate>,
    started: Instant,
) {
    loop {
        match stream.message().await {
            Ok(Some(message)) => {
                if tx.send(GrpcStreamUpdate::Message(message)).is_err() {
                    return;
                }
            }
            Ok(None) => {
                let _ = tx.send(GrpcStreamUpdate::Finished {
                    error: None,
                    elapsed: started.elapsed(),
                });
                return;
            }
            Err(status) => {
                let _ = tx.send(GrpcStreamUpdate::Finished {
                    error: Some(format!("{:?}: {}", status.code(), status.message())),
                    elapsed: started.elapsed(),
                });
                return;
            }
        }
    }
}

/// Renders a gRPC outcome as the response-tab transcript: status line, metadata and messages.
fn format_grpc_outcome(outcome: &grpc::GrpcOutcome) -> String {
    let mut text = format!(
        "GRPC {} {} · {} ms",
        outcome.status_code,
        outcome.status_name,
        outcome.elapsed.as_millis()
    );
    if !outcome.status_message.is_empty() {
        text.push_str(" · ");
        text.push_str(&outcome.status_message);
    }
    if !outcome.metadata.is_empty() {
        text.push('\n');
        for (name, value) in &outcome.metadata {
            text.push_str(&format!("{name}: {value}\n"));
        }
    }
    text.push('\n');
    for message in &outcome.messages {
        text.push_str(
            &proto::message_to_json(message)
                .unwrap_or_else(|error| format!("<could not render message: {error}>")),
        );
        text.push_str("\n\n");
    }
    text.trim_end().to_string()
}

fn build_initial_form_rows(
    operation: &Operation,
    content_type: &str,
    ui_language: &str,
    window: &mut Window,
    cx: &mut Context<Workspace>,
    subscriptions: &mut Vec<Subscription>,
) -> Vec<RequestFormRow> {
    let name_placeholder = ui_text(ui_language, "Field name");
    let value_placeholder = ui_text(ui_language, "Field value");
    let mut rows = Vec::new();

    if let Some(props) = operation
        .request_body
        .as_ref()
        .and_then(|rb| rb.get("content"))
        .and_then(|c| c.get(content_type))
        .and_then(|m| m.get("schema"))
        .and_then(|s| s.get("properties"))
        .and_then(serde_json::Value::as_object)
    {
        for (prop_name, prop_schema) in props {
            let is_binary = prop_schema
                .get("format")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|f| {
                    f.eq_ignore_ascii_case("binary") || f.eq_ignore_ascii_case("byte")
                });
            let default_val = prop_schema
                .get("example")
                .or_else(|| prop_schema.get("default"))
                .map(|v| {
                    v.as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| v.to_string())
                })
                .unwrap_or_default();
            let name_input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(name_placeholder.clone())
                    .default_value(prop_name.clone())
            });
            let value_input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(value_placeholder.clone())
                    .default_value(default_val)
            });
            observe_request_input(&name_input, cx, subscriptions);
            observe_request_input(&value_input, cx, subscriptions);
            rows.push(RequestFormRow {
                name_input,
                value_input,
                kind: if is_binary && content_type.eq_ignore_ascii_case("multipart/form-data") {
                    FormFieldKind::File
                } else {
                    FormFieldKind::Text
                },
                file_path: None,
                enabled: true,
            });
        }
    }

    if rows.is_empty() {
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder(name_placeholder));
        let value_input = cx.new(|cx| InputState::new(window, cx).placeholder(value_placeholder));
        observe_request_input(&name_input, cx, subscriptions);
        observe_request_input(&value_input, cx, subscriptions);
        rows.push(RequestFormRow {
            name_input,
            value_input,
            kind: FormFieldKind::Text,
            file_path: None,
            enabled: true,
        });
    }

    rows
}

/// Next free index for a list-argument row family (`base.0`, `base.1`, …).
fn next_list_index(names: &[&str], base: &str) -> usize {
    names
        .iter()
        .filter_map(|name| name.rsplit_once('.'))
        .filter(|(candidate, index)| *candidate == base && index.parse::<usize>().is_ok())
        .filter_map(|(_, index)| index.parse::<usize>().ok())
        .max()
        .map(|max| max + 1)
        .unwrap_or(0)
}

fn reindexed_list_names(names: &[String], base: &str) -> Vec<String> {
    let mut index = 0;
    names
        .iter()
        .map(|name| {
            if let Some((candidate, suffix)) = name.rsplit_once('.')
                && candidate == base
                && suffix.parse::<usize>().is_ok()
            {
                let renamed = format!("{base}.{index}");
                index += 1;
                renamed
            } else {
                name.clone()
            }
        })
        .collect()
}

fn move_list_item(names: &mut [String], row_index: usize, delta: isize) -> bool {
    let Some((base, index)) = names
        .get(row_index)
        .and_then(|name| name.rsplit_once('.'))
        .and_then(|(base, index)| {
            index
                .parse::<usize>()
                .ok()
                .map(|index| (base.to_string(), index))
        })
    else {
        return false;
    };
    let target = index as isize + delta;
    if target < 0 {
        return false;
    }
    let target_name = format!("{base}.{target}");
    let Some(sibling) = names.iter().position(|name| name == &target_name) else {
        return false;
    };
    names.swap(row_index, sibling);
    true
}

#[cfg(test)]
mod list_tests {
    use super::{move_list_item, next_list_index, reindexed_list_names};

    #[test]
    fn finds_the_next_list_index() {
        assert_eq!(next_list_index(&[], "tags"), 0);
        assert_eq!(
            next_list_index(&["tags.0", "tags.2", "other.1", "tags.name"], "tags"),
            3
        );
    }

    #[test]
    fn reindexes_and_moves_list_items() {
        let names = ["values.0", "values.2", "other.1", "values.name"].map(str::to_string);
        assert_eq!(
            reindexed_list_names(&names, "values"),
            vec![
                "values.0".to_string(),
                "values.1".to_string(),
                "other.1".to_string(),
                "values.name".to_string()
            ]
        );
        let mut movable = vec!["values.0".to_string(), "values.1".to_string()];
        assert!(move_list_item(&mut movable, 0, 1));
        assert_eq!(
            movable,
            vec!["values.1".to_string(), "values.0".to_string()]
        );
        assert!(move_list_item(&mut movable, 0, -1));
        assert_eq!(
            movable,
            vec!["values.0".to_string(), "values.1".to_string()]
        );
        assert!(!move_list_item(&mut movable, 0, -1));
    }
}

#[cfg(test)]
mod grpc_tests {
    use std::time::Duration;

    use super::{format_grpc_outcome, grpc};

    #[test]
    fn formats_grpc_outcomes_with_status_metadata_and_messages() {
        let outcome = grpc::GrpcOutcome {
            messages: Vec::new(),
            status_code: 0,
            status_name: "OK".to_string(),
            status_message: String::new(),
            metadata: vec![("content-type".to_string(), "application/grpc".to_string())],
            elapsed: Duration::from_millis(12),
        };
        let text = format_grpc_outcome(&outcome);
        assert!(text.starts_with("GRPC 0 OK · 12 ms"), "{text}");
        assert!(text.contains("content-type: application/grpc"), "{text}");
    }
}
