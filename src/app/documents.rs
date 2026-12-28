//! Document lifecycle: open/save/close, file watching, drafts and validation.

use super::*;

/// How the toolbar Save control should present for the active document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SaveButtonState {
    /// Unsaved edits: emphasized, always labeled.
    Dirty,
    /// Clean, but saving still does something meaningful (untitled document,
    /// extension/format mismatch, or a pending external change).
    Actionable,
    /// Clean and saved: subdued, not actionable.
    Saved,
}

/// Decides the Save control's presentation from the document's state. Save
/// must stay available whenever `save_active` would do real work: it routes
/// to Save As for untitled or extension-mismatched documents.
pub(super) fn save_button_state(
    dirty: bool,
    has_path: bool,
    extension_matches: bool,
    external_change: bool,
) -> SaveButtonState {
    if dirty {
        SaveButtonState::Dirty
    } else if !has_path || !extension_matches || external_change {
        SaveButtonState::Actionable
    } else {
        SaveButtonState::Saved
    }
}

impl Workspace {
    pub(super) fn add_document(
        &mut self,
        title: String,
        path: Option<PathBuf>,
        contents: String,
        language: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.add_document_with_saved(title, path, contents, None, language, window, cx);
    }

    #[allow(clippy::too_many_arguments)]
    fn add_document_with_saved(
        &mut self,
        title: String,
        path: Option<PathBuf>,
        contents: String,
        saved_contents_override: Option<String>,
        language: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.welcome_screen = false;
        if let Some(path) = path.as_ref()
            && let Some(index) = self
                .documents
                .iter()
                .position(|document| document.path.as_ref() == Some(path))
        {
            self.active_document = index;
            return;
        }

        let id = self.next_document_id;
        self.next_document_id += 1;
        let saved_contents = saved_contents_override.unwrap_or_else(|| {
            path.as_ref()
                .and_then(|path| fs::read_to_string(path).ok())
                .unwrap_or_default()
        });
        let format_provider = Rc::new(OpenApiFormatCodeActionProvider {
            language,
            title: ui_text(&self.settings.ui_language, "Format API document"),
        });
        let attached_schema = Rc::new(RefCell::new(None));
        let editor = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .language(language)
                .line_number(self.settings.show_line_numbers)
                .soft_wrap(self.settings.word_wrap)
                .tab_size(TabSize {
                    tab_size: self.settings.indent_size as usize,
                    hard_tabs: false,
                })
                .folding(true)
                .default_value(contents);
            if language == "proto" {
                state.lsp_mut().completion_provider = Some(Rc::new(ProtoCompletionProvider));
                state.lsp_mut().hover_provider = Some(Rc::new(ProtoHoverProvider));
            } else if language == crate::graphql::LANGUAGE {
                state.lsp_mut().definition_provider =
                    Some(Rc::new(crate::openapi_lsp::GraphqlDefinitionProvider {
                        attached_schema: attached_schema.clone(),
                    }));
                state.lsp_mut().completion_provider =
                    Some(Rc::new(crate::openapi_lsp::GraphqlCompletionProvider {
                        attached_schema: attached_schema.clone(),
                    }));
                state.lsp_mut().hover_provider =
                    Some(Rc::new(crate::openapi_lsp::GraphqlHoverProvider {
                        attached_schema: attached_schema.clone(),
                    }));
            } else {
                state.lsp_mut().definition_provider = Some(Rc::new(OpenApiDefinitionProvider));
                state.lsp_mut().completion_provider = Some(Rc::new(OpenApiCompletionProvider));
                state.lsp_mut().hover_provider = Some(Rc::new(OpenApiHoverProvider));
            }
            state.lsp_mut().code_action_providers.push(Rc::new(
                crate::openapi_lsp::GraphqlIntrospectionCodeActionProvider,
            ));
            state.lsp_mut().code_action_providers.push(Rc::new(
                crate::openapi_lsp::GraphqlAttachedSchemaCodeActionProvider {
                    attached_schema: attached_schema.clone(),
                },
            ));
            state
                .lsp_mut()
                .code_action_providers
                .push(format_provider.clone());
            state
        });
        let subscription = cx.subscribe(&editor, move |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                if let Some(document) = this.documents.iter_mut().find(|document| document.id == id)
                {
                    document.dirty = true;
                }
                this.persist_drafts(cx);
                this.schedule_validation(id, false, cx);
                cx.notify();
            }
        });
        let observation = cx.observe(&editor, |_, _, cx| cx.notify());
        // Losing editor focus ends any half-typed Vim mapping: Vim discards
        // pending input when the window/insert session goes away.
        let blur_handle = editor.read(cx).focus_handle(cx).clone();
        let blur_subscription = cx.on_blur(&blur_handle, window, move |this, _, cx| {
            this.cancel_vim_timeout();
            if let Some(document) = this.documents.iter_mut().find(|document| document.id == id) {
                document.vim_engine.drop_pending_prefix();
                document.vim_block_insert = None;
            }
            cx.notify();
        });
        if let Some(path) = path.as_ref() {
            self.watch_path(path);
        }
        let mut vim_engine = VimEngine::new(&self.vim_globals);
        vim_engine.configure(
            self.settings.show_line_numbers,
            super::vim_engine::VIM_TAB_WIDTH,
        );
        let vim_options = vim_engine.summary().options;
        self.documents.push(Document {
            id,
            title,
            path,
            language,
            editor,
            vim_engine,
            saved_contents,
            dirty: false,
            external_change: false,
            diagnostics: Vec::new(),
            spec_diagnostics: Vec::new(),
            spec_locations: HashMap::new(),
            is_swagger2: false,
            is_graphql: false,
            attached_schema,
            attached_schema_source: None,
            spec_document: None,
            api_info: None,
            operations: Vec::new(),
            proto_model: None,
            reflected: false,
            selected_operation: 0,
            expanded_operations: HashSet::new(),
            collapsed_tags: HashSet::new(),
            try_it_open: false,
            collapsed_schemas: HashSet::new(),
            collapsed_schema_nodes: HashSet::new(),
            schema_display_limit: SCHEMA_PAGE_SIZE,
            validation_generation: 0,
            validation_state: ValidationState::default(),
            vim_search_matches: Vec::new(),
            vim_search_current: None,
            vim_undo: VimUndoState::default(),
            vim_options,
            vim_block_insert: None,
            _subscription: subscription,
            _observation: observation,
            _blur_subscription: blur_subscription,
        });
        self.active_document = self.documents.len() - 1;
        self.persist_workspace();
        self.schedule_validation(id, false, cx);
        cx.notify();
    }

    pub(super) fn active(&self) -> Option<&Document> {
        self.documents.get(self.active_document)
    }

    pub(super) fn active_mut(&mut self) -> Option<&mut Document> {
        self.documents.get_mut(self.active_document)
    }

    pub(super) fn watch_path(&mut self, path: &Path) {
        let Some(directory) = path
            .parent()
            .filter(|directory| !directory.as_os_str().is_empty())
        else {
            return;
        };
        let directory = directory.to_path_buf();
        if !self.watched_directories.insert(directory.clone()) {
            return;
        }
        if let Some(watcher) = self.file_watcher.as_mut()
            && let Err(error) = watcher.watch(&directory, notify::RecursiveMode::NonRecursive)
        {
            self.watched_directories.remove(&directory);
            self.status = ui_text_with(
                &self.settings.ui_language,
                "Could not watch {directory}: {error}",
                &[
                    ("{directory}", &directory.display().to_string()),
                    ("{error}", &error.to_string()),
                ],
            );
        }
    }

    pub(super) fn persist_drafts(&mut self, cx: &mut Context<Self>) {
        self.draft_save_generation += 1;
        if !self
            .documents
            .iter()
            .any(|document| document.dirty || document.attached_schema.borrow().is_some())
        {
            save_drafts(&[]);
            return;
        }
        let generation = self.draft_save_generation;
        let workspace = cx.entity();
        cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            workspace.update(cx, |workspace, cx| {
                if workspace.draft_save_generation == generation {
                    workspace.persist_drafts_now(cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn persist_drafts_now(&self, cx: &mut Context<Self>) {
        let drafts = self
            .documents
            .iter()
            .filter(|document| document.dirty || document.attached_schema.borrow().is_some())
            .map(|document| DocumentDraft {
                path: document.path.clone(),
                title: document.title.clone(),
                language: document.language.to_string(),
                contents: document.editor.read(cx).value().to_string(),
                dirty: document.dirty,
                attached_schema: document.attached_schema.borrow().clone(),
                attached_schema_source: document.attached_schema_source.clone(),
            })
            .collect::<Vec<_>>();
        save_drafts(&drafts);
    }

    pub(super) fn mark_external_change(&mut self, path: &Path, cx: &mut Context<Self>) {
        let is_home_vimrc = directories::UserDirs::new()
            .map(|dirs| dirs.home_dir().join(".vimcorerc"))
            .is_some_and(|vimrc| {
                vimrc == path
                    || fs::canonicalize(&vimrc)
                        .ok()
                        .zip(fs::canonicalize(path).ok())
                        .is_some_and(|(a, b)| a == b)
            });
        if is_home_vimrc {
            for document in &mut self.documents {
                document.vim_engine.reload_config();
            }
            self.status = ui_text(&self.settings.ui_language, "Reloaded Vim configuration");
            cx.notify();
            return;
        }
        let canonical_event = fs::canonicalize(path).ok();
        let Some(document) = self.documents.iter_mut().find(|document| {
            document.path.as_deref() == Some(path)
                || canonical_event.as_ref().is_some_and(|event_canon| {
                    document
                        .path
                        .as_deref()
                        .and_then(|doc_path| fs::canonicalize(doc_path).ok())
                        .as_ref()
                        == Some(event_canon)
                })
        }) else {
            return;
        };
        let disk_contents = match fs::read_to_string(path) {
            Ok(contents) => Some(contents),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return,
        };
        if disk_contents.as_deref() == Some(document.saved_contents.as_str()) {
            return;
        }
        if disk_contents
            .as_deref()
            .is_some_and(|contents| contents == document.editor.read(cx).value().as_ref())
        {
            document.saved_contents = disk_contents.unwrap_or_default();
            document.dirty = false;
            document.external_change = false;
            self.persist_drafts(cx);
            cx.notify();
            return;
        }
        document.external_change = true;
        let title = document.title.clone();
        self.status = ui_text_with(
            &self.settings.ui_language,
            "{title} changed on disk; choose whether to reload",
            &[("{title}", &title)],
        );
        cx.notify();
    }

    pub(super) fn reload_external_change(
        &mut self,
        document_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((path, editor)) = self
            .documents
            .iter()
            .find(|document| document.id == document_id && document.external_change)
            .and_then(|document| Some((document.path.clone()?, document.editor.clone())))
        else {
            return;
        };
        let contents = match fs::read_to_string(&path) {
            Ok(contents) => contents,
            Err(error) => {
                self.status = ui_text_with(
                    &self.settings.ui_language,
                    "Could not reload {path}: {error}",
                    &[
                        ("{path}", &path.display().to_string()),
                        ("{error}", &error.to_string()),
                    ],
                );
                cx.notify();
                return;
            }
        };
        let language = language_for_path(&path, &contents);
        editor.update(cx, |state, cx| {
            state.set_value(contents.clone(), window, cx);
            state.set_highlighter(language, cx);
        });
        if let Some(document) = self
            .documents
            .iter_mut()
            .find(|document| document.id == document_id)
        {
            document.language = language;
            document.saved_contents = contents;
            document.dirty = false;
            document.external_change = false;
        }
        self.set_document_diagnostics(document_id, Vec::new(), cx);
        self.persist_drafts(cx);
        self.status = ui_text_with(
            &self.settings.ui_language,
            "Reloaded {path}",
            &[("{path}", &path.display().to_string())],
        );
        cx.notify();
    }

    pub(super) fn set_document_diagnostics(
        &mut self,
        document_id: u64,
        diagnostics: Vec<Diagnostic>,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = self
            .documents
            .iter_mut()
            .find(|document| document.id == document_id)
        else {
            return;
        };
        document.diagnostics = diagnostics.clone();
        document.editor.update(cx, |state, cx| {
            let text = state.text().clone();
            if let Some(diagnostic_set) = state.diagnostics_mut() {
                diagnostic_set.reset(&text);
                diagnostic_set.extend(diagnostics);
            }
            cx.notify();
        });
    }

    pub(super) fn schedule_validation(
        &mut self,
        document_id: u64,
        fetch_remote_refs: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = self
            .documents
            .iter_mut()
            .find(|document| document.id == document_id)
        else {
            return;
        };
        // Reflected documents are descriptor-backed; the editor text is only a placeholder.
        if document.reflected {
            document.validation_state = ValidationState::Valid;
            return;
        }
        document.validation_generation += 1;
        document.validation_state = ValidationState::Pending;
        let generation = document.validation_generation;
        let runtime = self.runtime.clone();
        let workspace = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            let Some(workspace) = workspace.upgrade() else {
                return;
            };
            enum PendingValidation {
                Proto {
                    source: String,
                    path: Option<PathBuf>,
                    include_paths: Vec<PathBuf>,
                },
                Spec {
                    source: String,
                    format: Format,
                    path: Option<PathBuf>,
                    graphql_document: bool,
                    attached_schema: Option<String>,
                },
            }
            let pending = workspace.update(cx, |workspace, cx| {
                let validation_limit = workspace
                    .settings
                    .validation_limit_mb
                    .saturating_mul(1024 * 1024);
                let include_paths = workspace.proto_include_paths();
                let document = workspace
                    .documents
                    .iter_mut()
                    .find(|document| document.id == document_id)?;
                if document.reflected || document.validation_generation != generation {
                    return None;
                }
                let source = document.editor.read(cx).value().to_string();
                if source.len() > validation_limit {
                    document.validation_state = ValidationState::Skipped;
                    document.spec_document = None;
                    document.api_info = None;
                    document.proto_model = None;
                    document.operations.clear();
                    document.spec_diagnostics.clear();
                    document.spec_locations.clear();
                    document.is_swagger2 = false;
                    workspace.set_document_diagnostics(document_id, Vec::new(), cx);
                    workspace.status = format!(
                        "Document exceeds {} MiB; automatic validation skipped",
                        workspace.settings.validation_limit_mb
                    );
                    cx.notify();
                    return None;
                }
                let path = document.path.clone();
                if document.language == "proto" {
                    return Some(PendingValidation::Proto {
                        source,
                        path,
                        include_paths,
                    });
                }
                let format = if document.language == "json" {
                    Format::Json
                } else {
                    Format::Yaml
                };
                let graphql_document =
                    crate::graphql::should_analyze(&source, format, document.language);
                document.is_graphql = graphql_document;
                let attached_schema = document.attached_schema.borrow().clone();
                Some(PendingValidation::Spec {
                    source,
                    format,
                    path,
                    graphql_document,
                    attached_schema,
                })
            });
            let Some(pending) = pending else {
                return;
            };
            match pending {
                PendingValidation::Proto {
                    source,
                    path,
                    include_paths,
                } => {
                    let result = runtime
                        .spawn_blocking(move || {
                            proto::analyze(&source, path.as_deref(), &include_paths)
                        })
                        .await;
                    match result {
                        Ok(analysis) => {
                            workspace.update(cx, |workspace, cx| {
                                workspace.apply_proto_analysis(
                                    document_id,
                                    generation,
                                    analysis,
                                    cx,
                                );
                            });
                        }
                        Err(_) => {
                            workspace.update(cx, |workspace, cx| {
                                workspace.clear_validation_pending(document_id, generation, cx);
                            });
                        }
                    }
                }
                PendingValidation::Spec {
                    source,
                    format,
                    path,
                    graphql_document,
                    attached_schema,
                } => {
                    let result = runtime
                        .spawn_blocking(move || {
                            if graphql_document {
                                match attached_schema.as_deref() {
                                    Some(attached) => crate::graphql::analyze_with_schema(
                                        &source,
                                        format,
                                        Some(attached),
                                    ),
                                    None => crate::graphql::analyze(&source, format),
                                }
                            } else {
                                spec::analyze(&source, format, path.as_deref(), fetch_remote_refs)
                            }
                        })
                        .await;
                    match result {
                        Ok(analysis) => {
                            workspace.update(cx, |workspace, cx| {
                                workspace.apply_analysis(document_id, generation, analysis, cx);
                            });
                        }
                        Err(_) => {
                            workspace.update(cx, |workspace, cx| {
                                workspace.clear_validation_pending(document_id, generation, cx);
                            });
                        }
                    }
                }
            }
        })
        .detach();
    }

    pub(super) fn apply_analysis(
        &mut self,
        document_id: u64,
        generation: u64,
        analysis: spec::Analysis,
        cx: &mut Context<Self>,
    ) {
        let (diagnostics, problem_count) = {
            let Some(document) = self
                .documents
                .iter_mut()
                .find(|document| document.id == document_id)
            else {
                return;
            };
            if document.validation_generation != generation {
                return;
            }
            document.validation_state = if analysis.diagnostics.is_empty() {
                ValidationState::Valid
            } else {
                ValidationState::Problems
            };
            document.spec_locations = analysis.locations;
            document.is_swagger2 = analysis.is_swagger2;
            let doc_path = document.path.clone();
            let next_api_info = analysis
                .value
                .as_ref()
                .map(|val| api::api_info_with_base(val, doc_path.as_deref()));
            if let Some(next_api_info) = &next_api_info {
                for (schema_name, _) in &next_api_info.schemas {
                    let existed = document.api_info.as_ref().is_some_and(|api_info| {
                        api_info.schemas.iter().any(|(name, _)| name == schema_name)
                    });
                    if !existed {
                        document.collapsed_schemas.insert(schema_name.clone());
                    }
                }
            }
            document.api_info = next_api_info;
            document.operations = analysis
                .value
                .as_ref()
                .map(|val| api::operations_with_base(val, doc_path.as_deref()))
                .unwrap_or_default();
            document.selected_operation = document
                .selected_operation
                .min(document.operations.len().saturating_sub(1));
            document
                .expanded_operations
                .retain(|index| *index < document.operations.len());
            if !document
                .expanded_operations
                .contains(&document.selected_operation)
            {
                document.try_it_open = false;
            }
            document.spec_document = analysis.document;
            document.spec_diagnostics = analysis.diagnostics.clone();
            let diagnostics = analysis
                .diagnostics
                .iter()
                .map(|diagnostic| {
                    let range = Position::new(
                        diagnostic.range.start_line.try_into().unwrap_or(u32::MAX),
                        diagnostic.range.start_column.try_into().unwrap_or(u32::MAX),
                    )
                        ..Position::new(
                            diagnostic.range.end_line.try_into().unwrap_or(u32::MAX),
                            diagnostic.range.end_column.try_into().unwrap_or(u32::MAX),
                        );
                    let severity = match diagnostic.severity {
                        spec::Severity::Error => DiagnosticSeverity::Error,
                        spec::Severity::Warning => DiagnosticSeverity::Warning,
                        spec::Severity::Info => DiagnosticSeverity::Info,
                    };
                    Diagnostic::new(range, diagnostic.message.clone()).with_severity(severity)
                })
                .collect::<Vec<_>>();
            (diagnostics, document.spec_diagnostics.len())
        };
        let is_graphql = self
            .documents
            .iter()
            .find(|document| document.id == document_id)
            .is_some_and(|document| document.is_graphql);
        let operation_updates = self
            .documents
            .iter()
            .find(|document| document.id == document_id)
            .map(|document| {
                document
                    .operations
                    .iter()
                    .enumerate()
                    .map(|(index, operation)| {
                        (
                            operation.method.clone(),
                            operation.path.clone(),
                            index,
                            operation.summary.clone(),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for tab in self
            .request_tabs
            .iter_mut()
            .filter(|tab| tab.document_id == document_id)
        {
            if let Some((_, _, index, summary)) = operation_updates
                .iter()
                .find(|(method, path, _, _)| method == &tab.method && path == &tab.operation_path)
            {
                tab.operation_index = *index;
                tab.summary = summary.clone();
            }
        }
        self.set_document_diagnostics(document_id, diagnostics, cx);
        self.status = if is_graphql {
            if problem_count == 0 {
                ui_text(&self.settings.ui_language, "GraphQL document is valid")
            } else {
                ui_text_with(
                    &self.settings.ui_language,
                    "GraphQL validation found {count} problem(s)",
                    &[("{count}", &problem_count.to_string())],
                )
            }
        } else if problem_count == 0 {
            ui_text(&self.settings.ui_language, "OpenAPI document is valid")
        } else {
            ui_text_with(
                &self.settings.ui_language,
                "OpenAPI validation found {count} problem(s)",
                &[("{count}", &problem_count.to_string())],
            )
        };
        cx.notify();
    }

    /// Extra include roots for protobuf imports, on top of the document's own directory.
    fn proto_include_paths(&self) -> Vec<PathBuf> {
        self.settings.proto_include_paths.clone()
    }

    pub(super) fn apply_proto_analysis(
        &mut self,
        document_id: u64,
        generation: u64,
        analysis: proto::Analysis,
        cx: &mut Context<Self>,
    ) {
        let (diagnostics, problem_count) = {
            let Some(document) = self
                .documents
                .iter_mut()
                .find(|document| document.id == document_id)
            else {
                return;
            };
            if document.validation_generation != generation || document.reflected {
                return;
            }
            document.validation_state = if analysis.diagnostics.is_empty() {
                ValidationState::Valid
            } else {
                ValidationState::Problems
            };
            document.proto_model = analysis.model;
            document.api_info = document.proto_model.as_ref().map(proto::preview_api_info);
            document.operations = document
                .proto_model
                .as_ref()
                .map(proto::preview_operations)
                .unwrap_or_default();
            document.selected_operation = document
                .selected_operation
                .min(document.operations.len().saturating_sub(1));
            document
                .expanded_operations
                .retain(|index| *index < document.operations.len());
            document.spec_document = None;
            document.spec_diagnostics.clear();
            document.spec_locations = document
                .proto_model
                .as_ref()
                .map(|model| {
                    model
                        .locations
                        .iter()
                        .map(|(name, (line, column))| {
                            (
                                format!("grpc:{name}"),
                                spec::SourceRange {
                                    start_line: *line,
                                    start_column: *column,
                                    end_line: *line,
                                    end_column: column + 1,
                                },
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            document.is_swagger2 = false;
            let diagnostics = analysis
                .diagnostics
                .iter()
                .map(|diagnostic| {
                    let range = Position::new(
                        diagnostic.range.start_line.try_into().unwrap_or(u32::MAX),
                        diagnostic.range.start_column.try_into().unwrap_or(u32::MAX),
                    )
                        ..Position::new(
                            diagnostic.range.end_line.try_into().unwrap_or(u32::MAX),
                            diagnostic.range.end_column.try_into().unwrap_or(u32::MAX),
                        );
                    let severity = match diagnostic.severity {
                        proto::Severity::Error => DiagnosticSeverity::Error,
                        proto::Severity::Warning => DiagnosticSeverity::Warning,
                        proto::Severity::Info => DiagnosticSeverity::Info,
                    };
                    Diagnostic::new(range, diagnostic.message.clone()).with_severity(severity)
                })
                .collect::<Vec<_>>();
            (diagnostics, analysis.diagnostics.len())
        };
        self.set_document_diagnostics(document_id, diagnostics, cx);
        self.status = if problem_count == 0 {
            ui_text(&self.settings.ui_language, "Protobuf document is valid")
        } else {
            ui_text_with(
                &self.settings.ui_language,
                "Protobuf validation found {count} problem(s)",
                &[("{count}", &problem_count.to_string())],
            )
        };
        cx.notify();
    }

    pub(super) fn clear_validation_pending(
        &mut self,
        document_id: u64,
        generation: u64,
        cx: &mut Context<Self>,
    ) {
        if let Some(document) = self
            .documents
            .iter_mut()
            .find(|document| document.id == document_id)
            && document.validation_generation == generation
        {
            document.validation_state = ValidationState::Failed;
        }
        cx.notify();
    }

    pub(super) fn validate_active(&mut self, fetch_remote_refs: bool, cx: &mut Context<Self>) {
        if let Some((document_id, is_proto)) = self
            .active()
            .map(|document| (document.id, document.language == "proto"))
        {
            self.schedule_validation(document_id, fetch_remote_refs, cx);
            self.status = if is_proto {
                ui_text(&self.settings.ui_language, "Validating protobuf document…")
            } else if fetch_remote_refs {
                "Validating, including remote references…".to_string()
            } else {
                "Validating OpenAPI document…".to_string()
            };
            cx.notify();
        }
    }

    pub(super) fn toggle_operation(
        &mut self,
        document_id: u64,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(document) = self
            .documents
            .iter_mut()
            .find(|document| document.id == document_id)
        {
            if document.expanded_operations.remove(&index) {
                if document.selected_operation == index {
                    document.try_it_open = false;
                }
            } else {
                document.expanded_operations.insert(index);
                if document.selected_operation != index {
                    document.try_it_open = false;
                }
                document.selected_operation = index;
            }
        }
        self.request_validation_message.clear();
        cx.notify();
    }

    pub(super) fn toggle_tag(&mut self, document_id: u64, tag: &str, cx: &mut Context<Self>) {
        if let Some(document) = self
            .documents
            .iter_mut()
            .find(|document| document.id == document_id)
            && !document.collapsed_tags.remove(tag)
        {
            document.collapsed_tags.insert(tag.to_string());
        }
        cx.notify();
    }

    pub(super) fn show_more_schemas(&mut self, document_id: u64, cx: &mut Context<Self>) {
        if let Some(document) = self
            .documents
            .iter_mut()
            .find(|document| document.id == document_id)
        {
            document.schema_display_limit = document
                .schema_display_limit
                .saturating_add(SCHEMA_PAGE_SIZE);
        }
        cx.notify();
    }

    pub(super) fn toggle_schema_node(
        &mut self,
        document_id: u64,
        node_key: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(document) = self
            .documents
            .iter_mut()
            .find(|document| document.id == document_id)
            && !document.collapsed_schema_nodes.remove(&node_key)
        {
            document.collapsed_schema_nodes.insert(node_key);
        }
        cx.notify();
    }

    pub(super) fn request_preview_scroll(&mut self, target: PreviewScrollTarget) {
        self.pending_preview_scroll = Some(target);
        // Two render passes: pass 1 expands cards/sections and populates fresh
        // child_bounds; pass 2 aligns the scroll offset to the exact new bounds.
        self.pending_preview_scroll_passes = 2;
    }

    pub(super) fn push_preview_nav_location(&mut self, location: PreviewLocation) {
        if self.preview_nav_history.last() != Some(&location) {
            self.preview_nav_history.push(location);
            if self.preview_nav_history.len() > 24 {
                self.preview_nav_history.remove(0);
            }
        }
    }

    pub(super) fn navigate_preview_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(previous) = self.preview_nav_history.pop() else {
            return;
        };
        match previous {
            PreviewLocation::Operation {
                document_id,
                operation_index,
                ..
            } => {
                let Some(document_index) = self
                    .documents
                    .iter()
                    .position(|document| document.id == document_id)
                else {
                    cx.notify();
                    return;
                };
                self.active_document = document_index;
                self.operation_filter.update(cx, |state, cx| {
                    state.set_value(String::new(), window, cx);
                });
                self.method_filter.clear();
                self.deprecated_only = false;
                self.preview_section = PreviewSection::Endpoints;
                if let Some(document) = self.documents.get_mut(document_index)
                    && let Some(operation) = document.operations.get(operation_index)
                {
                    let tag = operation.tag.clone();
                    document.selected_operation = operation_index;
                    document.expanded_operations.insert(operation_index);
                    document.collapsed_tags.remove(&tag);
                    document.try_it_open = false;
                }
                self.request_preview_scroll(PreviewScrollTarget::Operation(operation_index));
            }
            PreviewLocation::Schema { document_id, name } => {
                self.operation_filter.update(cx, |state, cx| {
                    state.set_value(String::new(), window, cx);
                });
                self.preview_section = PreviewSection::Schemas;
                self.focused_schema = Some(name.clone());
                if let Some(document) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.id == document_id)
                {
                    document.collapsed_schemas.remove(&name);
                    if let Some(pos) = document.api_info.as_ref().and_then(|info| {
                        info.schemas
                            .iter()
                            .position(|(candidate, _)| candidate == &name)
                    }) {
                        document.schema_display_limit = document.schema_display_limit.max(pos + 1);
                    }
                }
                self.request_preview_scroll(PreviewScrollTarget::Schema(name));
            }
        }
        cx.notify();
    }

    pub(super) fn jump_to_operation_source(
        &mut self,
        document_id: u64,
        method: &str,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(document_index) = self
            .documents
            .iter()
            .position(|document| document.id == document_id)
        else {
            return;
        };
        let editor = self.documents[document_index].editor.clone();
        let locations = self.documents[document_index].spec_locations.clone();
        let is_proto = self.documents[document_index].language == "proto";
        let source = editor.read(cx).value().to_string();
        let method_lower = method.to_ascii_lowercase();
        let location = if is_proto {
            locations
                .get(&format!("grpc:{path}"))
                .map(|range| (range.start_line, range.start_column))
        } else {
            None
        }
        .or_else(|| {
            find_line_for_pointer_with_locations(
                &source,
                &["paths", path, &method_lower],
                &locations,
            )
        })
        .or_else(|| {
            find_line_for_pointer_with_locations(
                &source,
                &["webhooks", path, &method_lower],
                &locations,
            )
        })
        .or_else(|| find_line_for_pointer_with_locations(&source, &["paths", path], &locations));
        if let Some((line, column)) = location {
            let narrow_window = window.bounds().size.width.as_f32() < breakpoint::NARROW;
            if self.pane_layout == PaneLayout::Preview {
                self.pane_layout = if narrow_window {
                    PaneLayout::Editor
                } else {
                    PaneLayout::Split
                };
            }
            self.active_document = document_index;
            self.active_request_tab = None;
            self.settings_tab_active = false;
            editor.update(cx, |state, cx| {
                state.set_cursor_position(
                    Position::new(
                        line.try_into().unwrap_or(u32::MAX),
                        column.try_into().unwrap_or(u32::MAX),
                    ),
                    window,
                    cx,
                );
                state.focus(window, cx);
            });
            self.status = ui_text_with(
                &self.settings.ui_language,
                "Jumped to {method} {path} (line {line})",
                &[
                    ("{method}", method),
                    ("{path}", path),
                    ("{line}", &(line + 1).to_string()),
                ],
            );
            cx.notify();
        }
    }

    pub(super) fn jump_to_schema_source(
        &mut self,
        document_id: u64,
        schema_name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(document_index) = self
            .documents
            .iter()
            .position(|document| document.id == document_id)
        else {
            return;
        };
        let editor = self.documents[document_index].editor.clone();
        let locations = self.documents[document_index].spec_locations.clone();
        let is_proto = self.documents[document_index].language == "proto";
        let source = editor.read(cx).value().to_string();
        let proto_location = is_proto
            .then(|| locations.get(&format!("grpc:{schema_name}")))
            .flatten()
            .map(|range| (range.start_line, range.start_column));
        if let Some((line, column)) = proto_location.or_else(|| {
            find_line_for_pointer_with_locations(
                &source,
                &["components", "schemas", schema_name],
                &locations,
            )
        }) {
            let narrow_window = window.bounds().size.width.as_f32() < breakpoint::NARROW;
            if self.pane_layout == PaneLayout::Preview {
                self.pane_layout = if narrow_window {
                    PaneLayout::Editor
                } else {
                    PaneLayout::Split
                };
            }
            self.active_document = document_index;
            self.active_request_tab = None;
            self.settings_tab_active = false;
            editor.update(cx, |state, cx| {
                state.set_cursor_position(
                    Position::new(
                        line.try_into().unwrap_or(u32::MAX),
                        column.try_into().unwrap_or(u32::MAX),
                    ),
                    window,
                    cx,
                );
                state.focus(window, cx);
            });
            self.status = ui_text_with(
                &self.settings.ui_language,
                "Jumped to schema {name} (line {line})",
                &[("{name}", schema_name), ("{line}", &(line + 1).to_string())],
            );
            cx.notify();
        }
    }

    pub(super) fn sync_preview_to_cursor_line(
        &mut self,
        document_id: u64,
        line: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(document_index) = self
            .documents
            .iter()
            .position(|document| document.id == document_id)
        else {
            return;
        };
        let locations = self.documents[document_index].spec_locations.clone();
        let source = self.documents[document_index]
            .editor
            .read(cx)
            .value()
            .to_string();
        if self.documents[document_index].language == "proto" {
            // The nearest declaration above the cursor drives the preview.
            let nearest = locations
                .iter()
                .filter_map(|(key, range)| {
                    key.strip_prefix("grpc:")
                        .map(|name| (range.start_line, name.to_string()))
                })
                .filter(|(start_line, _)| *start_line <= line)
                .max_by_key(|(start_line, _)| *start_line);
            let Some((_, name)) = nearest else {
                return;
            };
            let operation_index =
                self.documents[document_index]
                    .operations
                    .iter()
                    .position(|operation| {
                        operation
                            .grpc
                            .as_ref()
                            .is_some_and(|grpc| grpc.method_path == name)
                            || operation.tag == name
                    });
            if let Some(operation_index) = operation_index {
                let tag = self.documents[document_index].operations[operation_index]
                    .tag
                    .clone();
                self.preview_section = PreviewSection::Endpoints;
                let document = &mut self.documents[document_index];
                document.selected_operation = operation_index;
                document.expanded_operations.insert(operation_index);
                document.collapsed_tags.remove(&tag);
                self.request_preview_scroll(PreviewScrollTarget::Operation(operation_index));
            } else if let Some(schema_position) = self.documents[document_index]
                .api_info
                .as_ref()
                .and_then(|info| {
                    info.schemas
                        .iter()
                        .position(|(candidate, _)| candidate == &name)
                })
            {
                self.preview_section = PreviewSection::Schemas;
                self.focused_schema = Some(name.clone());
                let document = &mut self.documents[document_index];
                document.collapsed_schemas.remove(&name);
                document.schema_display_limit =
                    document.schema_display_limit.max(schema_position + 1);
                self.request_preview_scroll(PreviewScrollTarget::Schema(name));
            }
            return;
        }
        match find_symbol_at_line_with_locations(&source, line, &locations) {
            Some(OpenApiSymbolAtLine::Operation { path, method }) => {
                if let Some(op_index) = self.documents[document_index]
                    .operations
                    .iter()
                    .position(|op| op.path == path && op.method == method)
                {
                    let tag = self.documents[document_index].operations[op_index]
                        .tag
                        .clone();
                    self.preview_section = PreviewSection::Endpoints;
                    let document = &mut self.documents[document_index];
                    document.selected_operation = op_index;
                    document.expanded_operations.insert(op_index);
                    document.collapsed_tags.remove(&tag);
                    self.request_preview_scroll(PreviewScrollTarget::Operation(op_index));
                }
            }
            Some(OpenApiSymbolAtLine::Schema { name }) => {
                let schema_pos =
                    self.documents[document_index]
                        .api_info
                        .as_ref()
                        .and_then(|info| {
                            info.schemas
                                .iter()
                                .position(|(candidate, _)| candidate == &name)
                        });
                if let Some(pos) = schema_pos {
                    self.preview_section = PreviewSection::Schemas;
                    self.focused_schema = Some(name.clone());
                    let document = &mut self.documents[document_index];
                    document.collapsed_schemas.remove(&name);
                    document.schema_display_limit = document.schema_display_limit.max(pos + 1);
                    self.request_preview_scroll(PreviewScrollTarget::Schema(name));
                }
            }
            None => {}
        }
    }

    pub(super) fn navigate_to_referring_operation(
        &mut self,
        document_id: u64,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview_section == PreviewSection::Schemas
            && let Some(current_schema) = self.focused_schema.clone()
        {
            self.push_preview_nav_location(PreviewLocation::Schema {
                document_id,
                name: current_schema,
            });
        }
        let Some(document_index) = self
            .documents
            .iter()
            .position(|document| document.id == document_id)
        else {
            return;
        };
        let Some((tag, method, path)) =
            self.documents[document_index]
                .operations
                .get(index)
                .map(|operation| {
                    (
                        operation.tag.clone(),
                        operation.method.clone(),
                        operation.path.clone(),
                    )
                })
        else {
            return;
        };

        self.active_document = document_index;
        self.operation_filter.update(cx, |state, cx| {
            state.set_value(String::new(), window, cx);
        });
        self.method_filter.clear();
        self.deprecated_only = false;
        self.preview_section = PreviewSection::Endpoints;
        if let Some(document) = self.documents.get_mut(document_index) {
            document.selected_operation = index;
            document.expanded_operations.insert(index);
            document.collapsed_tags.remove(&tag);
            document.try_it_open = false;
        }
        self.request_preview_scroll(PreviewScrollTarget::Operation(index));
        self.status = ui_text_with(
            &self.settings.ui_language,
            "Opened {method} {path} from its schema reference",
            &[("{method}", &method), ("{path}", &path)],
        );
        cx.notify();
    }

    pub(super) fn navigate_to_schema_definition(
        &mut self,
        document_id: u64,
        target: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.preview_section {
            PreviewSection::Endpoints => {
                if let Some(document) = self
                    .documents
                    .iter()
                    .find(|document| document.id == document_id)
                    && let Some(operation) = document.operations.get(document.selected_operation)
                {
                    self.push_preview_nav_location(PreviewLocation::Operation {
                        document_id,
                        operation_index: document.selected_operation,
                        label: format!("{} {}", operation.method, operation.path),
                    });
                }
            }
            PreviewSection::Schemas => {
                if let Some(current_schema) = self.focused_schema.clone()
                    && current_schema != target
                {
                    self.push_preview_nav_location(PreviewLocation::Schema {
                        document_id,
                        name: current_schema,
                    });
                }
            }
            PreviewSection::History => {}
        }
        self.operation_filter.update(cx, |state, cx| {
            state.set_value(String::new(), window, cx);
        });
        self.preview_section = PreviewSection::Schemas;
        self.focused_schema = Some(target.clone());
        if let Some(document) = self
            .documents
            .iter_mut()
            .find(|document| document.id == document_id)
        {
            document.collapsed_schemas.remove(&target);
            if let Some(pos) = document.api_info.as_ref().and_then(|info| {
                info.schemas
                    .iter()
                    .position(|(candidate, _)| candidate == &target)
            }) {
                document.schema_display_limit = document.schema_display_limit.max(pos + 1);
            }
        }
        self.request_preview_scroll(PreviewScrollTarget::Schema(target.clone()));
        self.status = ui_text_with(
            &self.settings.ui_language,
            "Opened schema definition for {target}",
            &[("{target}", &target)],
        );
        cx.notify();
    }

    // ---- next extracted chunk ----
    pub(super) fn open_path(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let contents = match fs::read_to_string(path) {
            Ok(contents) => contents,
            Err(error) => {
                self.status = ui_text_with(
                    &self.settings.ui_language,
                    "Could not open {path}: {error}",
                    &[
                        ("{path}", &path.display().to_string()),
                        ("{error}", &error.to_string()),
                    ],
                );
                cx.notify();
                return;
            }
        };
        let language = language_for_path(path, &contents);
        let title = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("Untitled")
            .to_string();
        self.add_document_with_saved(
            title,
            Some(path.to_path_buf()),
            contents.clone(),
            Some(contents),
            language,
            window,
            cx,
        );
        self.add_recent_file(path.to_path_buf());
        self.status = ui_text_with(
            &self.settings.ui_language,
            "Opened {path}",
            &[("{path}", &path.display().to_string())],
        );
        self.persist_workspace();
    }

    pub(super) fn open_file_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let runtime = self.runtime.clone();
        let workspace = cx.entity().downgrade();
        cx.spawn_in(window, async move |_, cx| {
            let picked = runtime
                .spawn_blocking(|| {
                    rfd::FileDialog::new()
                        .add_filter("API documents", &["yaml", "yml", "json", "proto"])
                        .add_filter("GraphQL", crate::graphql::EXTENSIONS)
                        .pick_file()
                })
                .await
                .ok()
                .flatten();
            let Some(path) = picked else {
                return;
            };
            let _ = workspace.update_in(cx, |this, window, cx| {
                this.open_path(&path, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn save_active(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some((path, language)) = self
            .active()
            .and_then(|document| Some((document.path.clone()?, document.language)))
        {
            if language_for_path(&path, "") == language {
                self.save_active_to(path, window, cx)
            } else {
                self.save_as(window, cx)
            }
        } else {
            self.save_as(window, cx)
        }
    }

    pub(super) fn save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let file_name = self
            .active()
            .map(|document| format!("{}.{}", file_stem(&document.title), document.language))
            .unwrap_or_else(|| "openapi.yaml".to_string());
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("API documents", &["yaml", "yml", "json", "proto"])
            .add_filter("GraphQL", crate::graphql::EXTENSIONS)
            .set_file_name(file_name)
            .save_file()
        {
            self.save_active_to(path, window, cx)
        } else {
            false
        }
    }

    pub(super) fn save_active_to(
        &mut self,
        path: PathBuf,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(document) = self.active() else {
            return false;
        };
        let contents = document.editor.read(cx).value().to_string();

        match atomic_write(&path, contents.as_bytes()) {
            Ok(()) => {
                let language = language_for_path(&path, "");
                let Some(document) = self.documents.get_mut(self.active_document) else {
                    return false;
                };
                document.path = Some(path.clone());
                document.title = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("Untitled")
                    .to_string();
                document.language = language;
                document.saved_contents = contents;
                document.dirty = false;
                document.external_change = false;
                document
                    .editor
                    .update(cx, |state, cx| state.set_highlighter(language, cx));
                self.add_recent_file(path.clone());
                self.watch_path(&path);
                self.status = ui_text_with(
                    &self.settings.ui_language,
                    "Saved {path}",
                    &[("{path}", &path.display().to_string())],
                );
                self.persist_workspace();
                self.persist_drafts(cx);
                cx.notify();
                true
            }
            Err(error) => {
                self.status = ui_text_with(
                    &self.settings.ui_language,
                    "Could not save {path}: {error}",
                    &[
                        ("{path}", &path.display().to_string()),
                        ("{error}", &error.to_string()),
                    ],
                );
                cx.notify();
                false
            }
        }
    }

    pub(super) fn export(&mut self, target: &'static str, cx: &mut Context<Self>) {
        let Some(document) = self.active() else {
            return;
        };
        let source = document.editor.read(cx).value().to_string();
        let contents = if document.language == crate::graphql::LANGUAGE {
            crate::graphql::export_schema(&source, target)
        } else {
            convert_document(&source, target)
        };
        let Some(contents) = contents else {
            self.status = ui_text_with(
                &self.settings.ui_language,
                "Cannot export invalid {language} as {target}",
                &[("{language}", document.language), ("{target}", target)],
            );
            cx.notify();
            return;
        };
        let default_name = format!("{}.{}", file_stem(&document.title), target);
        let ui_language = self.settings.ui_language.clone();
        let runtime = self.runtime.clone();
        let workspace = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let outcome = runtime
                .spawn_blocking(move || {
                    let path = rfd::FileDialog::new()
                        .add_filter(target, &[target])
                        .set_file_name(default_name)
                        .save_file()?;
                    Some((path.clone(), atomic_write(&path, contents.as_bytes())))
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
                            "Exported {path}",
                            &[("{path}", &path.display().to_string())],
                        )
                    }
                    Err(error) => {
                        this.status = ui_text_with(
                            &ui_language,
                            "Could not export file: {error}",
                            &[("{error}", &error.to_string())],
                        )
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn convert_active(
        &mut self,
        target: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = self.active() else {
            return;
        };
        let source = document.editor.read(cx).value().to_string();
        let Some(contents) = convert_document(&source, target) else {
            self.status = ui_text_with(
                &self.settings.ui_language,
                "Cannot convert invalid {language} to {target}",
                &[("{language}", document.language), ("{target}", target)],
            );
            cx.notify();
            return;
        };
        let editor = document.editor.clone();
        let Some(language) = language_from_string_checked(target) else {
            return;
        };
        editor.update(cx, |state, cx| {
            state.replace_all(contents, window, cx);
            state.set_highlighter(language, cx);
        });
        if let Some(document) = self.documents.get_mut(self.active_document) {
            document.language = language;
            document.dirty = true;
        }
        self.persist_drafts(cx);
        self.status = ui_text_with(
            &self.settings.ui_language,
            "Converted document to {language}",
            &[("{language}", &language.to_uppercase())],
        );
        cx.notify();
    }

    pub(super) fn format_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(document) = self.active() else {
            return;
        };
        if document.reflected {
            return;
        }
        let language = document.language;
        let editor = document.editor.clone();
        let source = editor.read(cx).value().to_string();
        let indent_size = self.settings.indent_size;
        let had_yaml_comments = language == "yaml" && has_yaml_comments(&source);
        if language == "proto" {
            if document.proto_model.is_none() {
                self.status = ui_text(
                    &self.settings.ui_language,
                    "Fix the protobuf errors before formatting",
                );
                cx.notify();
                return;
            }
            let formatted = proto::format_source(&source, indent_size as usize);
            if formatted == source {
                self.status = ui_text(&self.settings.ui_language, "Document is already formatted");
            } else {
                editor.update(cx, |state, cx| state.replace_all(formatted, window, cx));
                if let Some(document) = self.documents.get_mut(self.active_document) {
                    document.dirty = true;
                }
                self.persist_drafts(cx);
                self.status = ui_text(&self.settings.ui_language, "Formatted document");
            }
            cx.notify();
            return;
        }
        match format_document_contents_with_indent(&source, language, indent_size)
            .or_else(|| convert_document(&source, language))
        {
            Some(formatted) => {
                editor.update(cx, |state, cx| state.replace_all(formatted, window, cx));
                if let Some(document) = self.documents.get_mut(self.active_document) {
                    document.dirty = true;
                }
                self.persist_drafts(cx);
                self.status = if had_yaml_comments {
                    ui_text(
                        &self.settings.ui_language,
                        "Formatted document (note: YAML comments were stripped; Undo restores them)",
                    )
                } else {
                    ui_text(&self.settings.ui_language, "Formatted document")
                };
                cx.notify();
            }
            None => {
                self.status = ui_text_with(
                    &self.settings.ui_language,
                    "Cannot format invalid {language}",
                    &[("{language}", language)],
                );
                cx.notify();
            }
        }
    }

    pub(super) fn on_convert_swagger2(
        &mut self,
        _: &ConvertSwagger2,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = self.active() else {
            return;
        };
        let language = document.language;
        let editor = document.editor.clone();
        let source = editor.read(cx).value().to_string();
        let indent_size = self.settings.indent_size;
        match convert_swagger2_document(&source, language, indent_size) {
            Ok(converted) => {
                editor.update(cx, |state, cx| state.replace_all(converted, window, cx));
                if let Some(document) = self.documents.get_mut(self.active_document) {
                    document.dirty = true;
                    document.is_swagger2 = false;
                }
                self.persist_drafts(cx);
                self.status = ui_text(
                    &self.settings.ui_language,
                    "Converted Swagger 2.0 specification to OpenAPI 3.0.3",
                );
                cx.notify();
            }
            Err(error) => {
                self.status = ui_text_with(
                    &self.settings.ui_language,
                    "Could not convert Swagger 2.0 document: {error}",
                    &[("{error}", &error)],
                );
                cx.notify();
            }
        }
    }

    pub(super) fn on_bundle_external_refs(
        &mut self,
        _: &BundleExternalRefs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = self.active() else {
            return;
        };
        let Some(base_path) = document.path.clone() else {
            self.status = ui_text(
                &self.settings.ui_language,
                "Save the document to disk before bundling relative external $ref files",
            );
            cx.notify();
            return;
        };
        let language = document.language;
        let editor = document.editor.clone();
        let source = editor.read(cx).value().to_string();
        let indent_size = self.settings.indent_size;
        match bundle_document_contents(&source, &base_path, language, indent_size) {
            Ok((bundled, count)) => {
                if count == 0 {
                    self.status = ui_text(
                        &self.settings.ui_language,
                        "No external file $ref entries found to bundle",
                    );
                } else {
                    editor.update(cx, |state, cx| state.replace_all(bundled, window, cx));
                    if let Some(document) = self.documents.get_mut(self.active_document) {
                        document.dirty = true;
                    }
                    self.persist_drafts(cx);
                    self.status = ui_text_with(
                        &self.settings.ui_language,
                        "Bundled {count} external file reference(s) into local components",
                        &[("{count}", &count.to_string())],
                    );
                }
                cx.notify();
            }
            Err(error) => {
                self.status = ui_text_with(
                    &self.settings.ui_language,
                    "Could not bundle external references: {error}",
                    &[("{error}", &error)],
                );
                cx.notify();
            }
        }
    }

    pub(super) fn open_url(&mut self, cx: &mut Context<Self>) {
        let url = self.url_input.read(cx).value().trim().to_string();
        if url.is_empty() {
            self.status = ui_text(&self.settings.ui_language, "Enter a URL to open");
            cx.notify();
            return;
        }
        self.open_url_string(url, cx);
    }

    pub(super) fn open_url_string(&mut self, url: String, cx: &mut Context<Self>) {
        if url.starts_with("grpc://") || url.starts_with("grpcs://") {
            self.connect_grpc_target(url, cx);
            return;
        }
        let safe_url = api::safe_url_for_display(&url);
        self.status = ui_text_with(
            &self.settings.ui_language,
            "Fetching {url}…",
            &[("{url}", &safe_url)],
        );
        cx.notify();

        let client = self.http_client.clone();
        let url_for_request = url.clone();
        let safe_url_for_task = safe_url.clone();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        self.runtime.spawn(async move {
            let result = async {
                let response = client
                    .get(&url_for_request)
                    .send()
                    .await
                    .map_err(format_reqwest_error)?
                    .error_for_status()
                    .map_err(format_reqwest_error)?;
                let (contents, truncated) =
                    read_bounded_response(response, URL_IMPORT_RESPONSE_LIMIT).await?;
                if truncated {
                    return Err("URL response exceeds the 5 MiB import limit".to_string());
                }
                let contents = String::from_utf8_lossy(&contents).into_owned();
                Ok::<_, String>(contents)
            }
            .await;
            let _ = sender.send(result);
        });

        let entity = cx.entity();
        cx.spawn(async move |_, cx| {
            if let Ok(result) = receiver.await {
                entity.update(cx, |workspace, cx| match result {
                    Ok(contents) => {
                        let title = url::Url::parse(&safe_url_for_task)
                            .ok()
                            .and_then(|url| {
                                url.path_segments()
                                    .and_then(|mut segments| {
                                        segments.rfind(|segment| !segment.is_empty())
                                    })
                                    .map(str::to_string)
                            })
                            .filter(|title| title != "%3CREDACTED%3E")
                            .unwrap_or_else(|| "remote-spec.yaml".to_string());
                        let language = language_for_path(Path::new(&title), &contents);
                        workspace
                            .pending_documents
                            .push((title, None, contents, language));
                        workspace.status = ui_text_with(
                            &workspace.settings.ui_language,
                            "Opened {url}",
                            &[("{url}", &safe_url_for_task)],
                        );
                        cx.notify();
                    }
                    Err(error) => {
                        workspace.status = ui_text_with(
                            &workspace.settings.ui_language,
                            "Could not open URL: {error}",
                            &[("{error}", &error)],
                        );
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    /// Fetches a schema from the document's GraphQL endpoint with an
    /// introspection query and opens the result as a new SDL document.
    pub(super) fn fetch_graphql_schema(&mut self, cx: &mut Context<Self>) {
        let Some(document) = self.active() else {
            return;
        };
        let document_id = document.id;
        // Operation-only documents attach the fetched schema instead of
        // opening a second tab; schema documents open the SDL separately.
        let attach_to_document = document.is_graphql
            && document
                .operations
                .iter()
                .any(|operation| operation.path.starts_with("/operation/"));
        let server = document
            .api_info
            .as_ref()
            .and_then(|info| info.servers.first().cloned());
        let Some(server) = server else {
            self.status = ui_text(
                &self.settings.ui_language,
                "Add a GraphQL endpoint to the document (for example \"# @server https://api.example.com/graphql\") before fetching the schema",
            );
            cx.notify();
            return;
        };
        let safe_url = api::safe_url_for_display(&server);
        self.status = ui_text_with(
            &self.settings.ui_language,
            "Fetching GraphQL schema from {url}…",
            &[("{url}", &safe_url)],
        );
        cx.notify();

        // Introspection reuses the active request tab's auth and headers for
        // this document, falling back to the workspace defaults, plus session
        // cookies.
        let env_vars = self.active_env_variables();
        let mut server = api::substitute_env_vars(&server, &env_vars);
        let tab_auth = self
            .active_request_tab
            .and_then(|tab_id| {
                self.request_tabs
                    .iter()
                    .find(|tab| tab.id == tab_id && tab.document_id == document_id)
            })
            .map(|tab| {
                (
                    tab.auth_mode.clone(),
                    api::substitute_env_vars(&tab.auth_name_input.read(cx).value(), &env_vars),
                    api::substitute_env_vars(&tab.bearer_input.read(cx).value(), &env_vars),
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
                )
            });
        let (auth_mode, auth_name, auth_secret, mut request_headers) =
            tab_auth.unwrap_or_else(|| {
                (
                    self.auth_mode.clone(),
                    api::substitute_env_vars(&self.auth_name_input.read(cx).value(), &env_vars),
                    api::substitute_env_vars(&self.bearer_input.read(cx).value(), &env_vars),
                    Vec::new(),
                )
            });
        api::apply_auth(
            &auth_mode,
            &auth_name,
            &auth_secret,
            &mut server,
            &mut request_headers,
        );
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        if let Ok(parsed) = url::Url::parse(&server)
            && let Some(cookie) = self.cookie_jar.cookie_header_for_url(&parsed, now_secs)
        {
            request_headers.push(("Cookie".to_string(), cookie));
        }
        let safe_url = api::safe_url_for_display(&server);

        let client = self.http_client.clone();
        let server_for_request = server.clone();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        self.runtime.spawn(async move {
            let result =
                crate::graphql::fetch_introspection(&client, &server_for_request, &request_headers)
                    .await;
            let _ = sender.send(result);
        });

        let entity = cx.entity();
        let safe_url_for_task = safe_url.clone();
        cx.spawn(async move |_, cx| {
            if let Ok(result) = receiver.await {
                entity.update(cx, |workspace, cx| match result {
                    Ok(body) => {
                        if let Some(sdl) = crate::graphql::introspection_to_sdl(&body) {
                            if attach_to_document {
                                if let Some(document) = workspace
                                    .documents
                                    .iter_mut()
                                    .find(|document| document.id == document_id)
                                {
                                    *document.attached_schema.borrow_mut() = Some(sdl);
                                    document.attached_schema_source =
                                        Some(safe_url_for_task.clone());
                                }
                                workspace.schedule_validation(document_id, false, cx);
                                workspace.persist_drafts(cx);
                                workspace.status = ui_text_with(
                                    &workspace.settings.ui_language,
                                    "Attached GraphQL schema from {url}",
                                    &[("{url}", &safe_url_for_task)],
                                );
                            } else {
                                let title = url::Url::parse(&server)
                                    .ok()
                                    .and_then(|url| {
                                        url.host_str().map(|host| format!("{host}.graphql"))
                                    })
                                    .unwrap_or_else(|| "graphql-schema.graphql".to_string());
                                workspace.pending_documents.push((
                                    title,
                                    None,
                                    sdl,
                                    crate::graphql::LANGUAGE,
                                ));
                                workspace.status = ui_text_with(
                                    &workspace.settings.ui_language,
                                    "Fetched GraphQL schema from {url}",
                                    &[("{url}", &safe_url_for_task)],
                                );
                            }
                        } else {
                            workspace.status = ui_text_with(
                                &workspace.settings.ui_language,
                                "The endpoint did not return a GraphQL introspection result: {error}",
                                &[(
                                    "{error}",
                                    body.lines().next().unwrap_or("empty response"),
                                )],
                            );
                        }
                        cx.notify();
                    }
                    Err(error) => {
                        workspace.status = ui_text_with(
                            &workspace.settings.ui_language,
                            "Could not fetch the GraphQL schema: {error}",
                            &[("{error}", &error)],
                        );
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    /// Connects to a gRPC server and opens its reflected services as a browsable document.
    pub(super) fn connect_grpc_target(&mut self, input: String, cx: &mut Context<Self>) {
        let input = api::substitute_env_vars(&input, &self.active_env_variables());
        let target = match grpc::parse_target(&input) {
            Ok(target) => target,
            Err(error) => {
                self.status = error;
                cx.notify();
                return;
            }
        };
        let label = target.uri();
        self.status = ui_text_with(
            &self.settings.ui_language,
            "Connecting to {target}…",
            &[("{target}", &label)],
        );
        cx.notify();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let task_target = target.clone();
        self.runtime.spawn(async move {
            let result = async {
                let channel = grpc::connect(&task_target).await?;
                grpc::reflected_model(&channel, &task_target.uri()).await
            }
            .await;
            let _ = sender.send(result);
        });
        let entity = cx.entity();
        cx.spawn(async move |_, cx| {
            if let Ok(result) = receiver.await {
                entity.update(cx, |workspace, cx| match result {
                    Ok(model) => {
                        workspace
                            .pending_reflected_documents
                            .push((format!("gRPC {label}"), model));
                        workspace.status = ui_text_with(
                            &workspace.settings.ui_language,
                            "Discovered gRPC services at {target}",
                            &[("{target}", &label)],
                        );
                        cx.notify();
                    }
                    Err(error) => {
                        workspace.status = ui_text_with(
                            &workspace.settings.ui_language,
                            "Could not connect to gRPC server: {error}",
                            &[("{error}", &error)],
                        );
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    /// Adds a read-only document whose preview comes from reflected descriptors.
    pub(super) fn add_reflected_document(
        &mut self,
        title: String,
        model: ProtoModel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let contents = format!(
            "// gRPC descriptors reflected from {title}.\n// Browse the services in the API preview; request tabs talk to the server.\n"
        );
        self.add_document(title, None, contents, "proto", window, cx);
        let Some(document) = self.documents.last_mut() else {
            return;
        };
        document.reflected = true;
        document.validation_state = ValidationState::Valid;
        document.api_info = Some(proto::preview_api_info(&model));
        document.operations = proto::preview_operations(&model);
        document.proto_model = Some(model);
        document.spec_document = None;
        document.spec_diagnostics.clear();
        document.spec_locations.clear();
        document.is_swagger2 = false;
        let document_id = document.id;
        self.set_document_diagnostics(document_id, Vec::new(), cx);
        cx.notify();
    }

    pub(super) fn open_url_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url_input = self.url_input.clone();
        url_input.update(cx, |state, cx| {
            state.focus(window, cx);
        });
        let error_message = cx.new(|_| String::new());
        let workspace = cx.entity();
        let ui_language = self.settings.ui_language.clone();
        window.open_dialog(cx, move |dialog, _, cx| {
            let workspace = workspace.clone();
            let dialog_language = ui_language.clone();
            let error_for_ok = error_message.clone();
            let current_error = error_message.read(cx).clone();
            dialog
                .title(ui_text(&dialog_language, "Open URL"))
                .child(
                    v_flex()
                        .w_full()
                        .gap_1()
                        .child(Input::new(&url_input).w_full())
                        .when(!current_error.is_empty(), |this| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().red)
                                    .child(current_error),
                            )
                        }),
                )
                .on_ok(move |_, _, cx| {
                    let empty = workspace.update(cx, |workspace, cx| {
                        let value = workspace.url_input.read(cx).value().trim().to_string();
                        if value.is_empty() {
                            let message =
                                ui_text(&workspace.settings.ui_language, "Enter a URL to open");
                            workspace.status = message.clone();
                            cx.notify();
                            Some(message)
                        } else {
                            workspace.open_url(cx);
                            None
                        }
                    });
                    if let Some(message) = empty {
                        error_for_ok.update(cx, |err, cx| {
                            *err = message;
                            cx.notify();
                        });
                        false
                    } else {
                        error_for_ok.update(cx, |err, _| err.clear());
                        true
                    }
                })
                .footer({
                    let cancel_label = ui_text(&dialog_language, "Cancel");
                    let open_label = ui_text(&dialog_language, "Open");
                    DialogFooter::new()
                        .child(DialogClose::new().trigger(move |button| button.label(cancel_label)))
                        .child(
                            DialogAction::new()
                                .child(Button::new("submit-open-url").primary().label(open_label)),
                        )
                })
        });
    }

    pub(super) fn open_import_curl_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let initial_curl = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .filter(|text| {
                let trimmed = text.trim_start();
                trimmed.len() >= 4
                    && trimmed[..4].eq_ignore_ascii_case("curl")
                    && trimmed
                        .as_bytes()
                        .get(4)
                        .is_some_and(|b| b.is_ascii_whitespace() || *b == b'.')
            })
            .unwrap_or_default();
        let curl_editor = cx.new(|cx| {
            let state = EditorState::new(window, cx)
                .line_number(false)
                .soft_wrap(true)
                .folding(false)
                .default_value(initial_curl);
            state.focus(window, cx);
            state
        });
        let error_message = cx.new(|_| String::new());
        let workspace = cx.entity();
        let ui_language = self.settings.ui_language.clone();
        window.open_dialog(cx, move |dialog, _, cx| {
            let workspace = workspace.clone();
            let dialog_language = ui_language.clone();
            let editor_for_ok = curl_editor.clone();
            let error_for_ok = error_message.clone();
            let current_error = error_message.read(cx).clone();
            let border = cx.theme().border;
            let muted_foreground = cx.theme().muted_foreground;
            dialog
                .title(ui_text(&dialog_language, "Import cURL"))
                .child(
                    v_flex()
                        .w_full()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_foreground)
                                .child(ui_text(
                                    &dialog_language,
                                    "Paste a cURL command to create an OpenAPI document and open a ready-to-send request tab.",
                                )),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(160.))
                                .rounded_md()
                                .border_1()
                                .border_color(border)
                                .overflow_hidden()
                                .child(Editor::new(&curl_editor).size_full()),
                        )
                        .when(!current_error.is_empty(), |this| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().red)
                                    .child(current_error),
                            )
                        }),
                )
                .on_ok(move |_, window, cx| {
                    let raw = editor_for_ok.read(cx).value().to_string();
                    let result = workspace.update(cx, |workspace, cx| {
                        workspace.import_curl_command(&raw, window, cx)
                    });
                    match result {
                        Ok(()) => {
                            error_for_ok.update(cx, |err, _| err.clear());
                            true
                        }
                        Err(message) => {
                            error_for_ok.update(cx, |err, cx| {
                                *err = message;
                                cx.notify();
                            });
                            false
                        }
                    }
                })
                .footer({
                    let cancel_label = ui_text(&dialog_language, "Cancel");
                    let import_label = ui_text(&dialog_language, "Import");
                    DialogFooter::new()
                        .child(
                            DialogClose::new()
                                .trigger(move |button| button.label(cancel_label)),
                        )
                        .child(
                            DialogAction::new().child(
                                Button::new("submit-import-curl")
                                    .primary()
                                    .label(import_label),
                            ),
                        )
                })
        });
    }

    pub(super) fn import_curl_command(
        &mut self,
        raw: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let parsed = api::parse_curl(raw)?;
        let yaml = api::curl_to_openapi_yaml(&parsed);
        let title = format!(
            "{} {}.yaml",
            parsed.method,
            parsed.path.trim_start_matches('/')
        )
        .replace(" .yaml", " root.yaml");
        self.add_document(title, None, yaml.clone(), "yaml", window, cx);
        let Some(doc_index) = self.documents.len().checked_sub(1) else {
            return Err("Could not create document".to_string());
        };
        let document_id = self.documents[doc_index].id;
        if let Ok(value) = serde_yaml::from_str::<serde_json::Value>(&yaml) {
            self.documents[doc_index].api_info = Some(api::api_info(&value));
            self.documents[doc_index].operations = api::operations(&value);
        }
        self.open_request_tab(document_id, 0, window, cx);
        let Some(tab_id) = self.active_request_tab else {
            return Ok(());
        };

        // Apply server URL, auth, headers, content-type, and body onto the opened request tab.
        let tab_entities = self
            .request_tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .map(|tab| {
                (
                    tab.server_input.clone(),
                    tab.body_input.clone(),
                    tab.bearer_input.clone(),
                )
            });
        if let Some((server_input, body_input, bearer_input)) = tab_entities {
            let server_url = parsed.server_url.clone();
            server_input.update(cx, |state, cx| state.set_value(server_url, window, cx));

            if let Some(ct) = parsed.content_type.as_deref() {
                self.set_request_tab_content_type(tab_id, ct, window, cx);
            }

            if let Some(body) = parsed.body.as_ref() {
                let formatted = serde_json::from_str::<serde_json::Value>(body)
                    .ok()
                    .and_then(|v| serde_json::to_string_pretty(&v).ok())
                    .unwrap_or_else(|| body.clone());
                body_input.update(cx, |state, cx| state.set_value(formatted, window, cx));
                if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
                    tab.allow_adhoc_body = true;
                }
            }

            match &parsed.auth {
                api::ParsedCurlAuth::None => {}
                api::ParsedCurlAuth::Bearer(token) => {
                    self.set_request_tab_auth_mode(tab_id, "bearer", window, cx);
                    let token = token.clone();
                    bearer_input.update(cx, |state, cx| state.set_value(token, window, cx));
                }
                api::ParsedCurlAuth::Basic(creds) => {
                    self.set_request_tab_auth_mode(tab_id, "basic", window, cx);
                    let creds = creds.clone();
                    bearer_input.update(cx, |state, cx| state.set_value(creds, window, cx));
                }
            }

            if !parsed.headers.is_empty() {
                let mut header_rows = Vec::new();
                let mut new_subs = Vec::new();
                for (name, value) in &parsed.headers {
                    let name_input =
                        cx.new(|cx| InputState::new(window, cx).default_value(name.clone()));
                    let value_input =
                        cx.new(|cx| InputState::new(window, cx).default_value(value.clone()));
                    observe_request_input(&name_input, cx, &mut new_subs);
                    observe_request_input(&value_input, cx, &mut new_subs);
                    header_rows.push(RequestHeaderRow {
                        name_input,
                        value_input,
                        enabled: true,
                    });
                }
                if let Some(tab) = self.request_tabs.iter_mut().find(|tab| tab.id == tab_id) {
                    tab.headers = header_rows;
                    tab._subscriptions.extend(new_subs);
                }
            }
        }

        self.status = format!(
            "Imported cURL: {} {}{}",
            parsed.method, parsed.server_url, parsed.path
        );
        cx.notify();
        Ok(())
    }

    pub(super) fn close_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(document_id) = self.active().map(|document| document.id) else {
            return;
        };
        self.close_document_by_id(document_id, window, cx);
    }

    pub(super) fn close_document_by_id(
        &mut self,
        document_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((title, dirty)) = self
            .documents
            .iter()
            .find(|document| document.id == document_id)
            .map(|document| (document.title.clone(), document.dirty))
        else {
            return;
        };
        if dirty {
            self.confirm_close_document(document_id, title, window, cx);
        } else {
            self.close_document(document_id, window, cx);
        }
    }

    pub(super) fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pending_window_close_discards.clear();
        self.continue_close_window(window, cx);
    }

    pub(super) fn continue_close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next_dirty_document = self
            .documents
            .iter()
            .find(|document| {
                document.dirty && !self.pending_window_close_discards.contains(&document.id)
            })
            .map(|document| (document.id, document.title.clone()));
        let Some((document_id, title)) = next_dirty_document else {
            self.pending_window_close_discards.clear();
            let attached_only = self
                .documents
                .iter()
                .filter(|document| {
                    !document.dirty
                        && document.path.is_some()
                        && document.attached_schema.borrow().is_some()
                })
                .map(|document| DocumentDraft {
                    path: document.path.clone(),
                    title: document.title.clone(),
                    language: document.language.to_string(),
                    contents: document.saved_contents.clone(),
                    dirty: false,
                    attached_schema: document.attached_schema.borrow().clone(),
                    attached_schema_source: document.attached_schema_source.clone(),
                })
                .collect::<Vec<_>>();
            save_drafts(&attached_only);
            window.remove_window();
            return;
        };

        self.confirm_close_window_document(document_id, title, window, cx);
    }

    pub(super) fn confirm_close_window_document(
        &mut self,
        document_id: u64,
        title: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let workspace = cx.entity();
        let cancel_workspace = workspace.clone();
        let discard_workspace = workspace.clone();
        let save_workspace = workspace;
        let ui_language = self.settings.ui_language.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            let cancel_workspace = cancel_workspace.clone();
            let discard_workspace = discard_workspace.clone();
            let save_workspace = save_workspace.clone();
            let cancel_label = ui_text(&ui_language, "Cancel");
            let discard_label = ui_text(&ui_language, "Discard");
            let save_label = ui_text(&ui_language, "Save");
            dialog
                .title(ui_text(&ui_language, "Unsaved Changes"))
                .child(
                    ui_text(
                        &ui_language,
                        "Save changes to {title} before closing the window?",
                    )
                    .replace("{title}", &title),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("cancel-window-close")
                                .label(cancel_label)
                                .on_click(move |_, window, cx| {
                                    cancel_workspace.update(cx, |workspace, cx| {
                                        workspace.pending_window_close_discards.clear();
                                        window.close_dialog(cx);
                                    });
                                }),
                        )
                        .child(
                            Button::new("discard-window-document")
                                .danger()
                                .label(discard_label)
                                .on_click(move |_, window, cx| {
                                    discard_workspace.update(cx, |workspace, cx| {
                                        workspace.pending_window_close_discards.insert(document_id);
                                        window.close_dialog(cx);
                                        workspace.continue_close_window(window, cx);
                                    });
                                }),
                        )
                        .child(
                            Button::new("save-window-document")
                                .primary()
                                .label(save_label)
                                .on_click(move |_, window, cx| {
                                    save_workspace.update(cx, |workspace, cx| {
                                        if let Some(index) = workspace
                                            .documents
                                            .iter()
                                            .position(|document| document.id == document_id)
                                        {
                                            workspace.active_document = index;
                                            if workspace.save_active(window, cx) {
                                                window.close_dialog(cx);
                                                workspace.continue_close_window(window, cx);
                                            }
                                        }
                                    });
                                }),
                        ),
                )
        });
    }

    pub(super) fn confirm_close_document(
        &mut self,
        document_id: u64,
        title: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let workspace = cx.entity();
        let save_workspace = workspace.clone();
        let discard_workspace = workspace;
        let ui_language = self.settings.ui_language.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            let save_workspace = save_workspace.clone();
            let discard_workspace = discard_workspace.clone();
            let cancel_label = ui_text(&ui_language, "Cancel");
            let discard_label = ui_text(&ui_language, "Discard");
            let save_label = ui_text(&ui_language, "Save");
            dialog
                .title(ui_text(&ui_language, "Unsaved Changes"))
                .child(
                    ui_text(&ui_language, "Save changes to {title} before closing?")
                        .replace("{title}", &title),
                )
                .on_ok(move |_, window, cx| {
                    save_workspace.update(cx, |workspace, cx| {
                        let previous_active = workspace.active_document;
                        if let Some(index) = workspace
                            .documents
                            .iter()
                            .position(|document| document.id == document_id)
                        {
                            workspace.active_document = index;
                            if workspace.save_active(window, cx) {
                                workspace.close_document(document_id, window, cx);
                                return true;
                            }
                            workspace.active_document =
                                previous_active.min(workspace.documents.len().saturating_sub(1));
                        }
                        false
                    })
                })
                .footer(
                    DialogFooter::new()
                        .child(DialogClose::new().trigger(move |button| button.label(cancel_label)))
                        .child(
                            Button::new("discard-document")
                                .danger()
                                .label(discard_label)
                                .on_click(move |_, window, cx| {
                                    discard_workspace.update(cx, |workspace, cx| {
                                        workspace.close_document(document_id, window, cx);
                                        window.close_dialog(cx);
                                    });
                                }),
                        )
                        .child(
                            DialogAction::new().child(
                                Button::new("save-and-close-document")
                                    .primary()
                                    .label(save_label),
                            ),
                        ),
                )
        });
    }

    pub(super) fn close_document(
        &mut self,
        document_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .documents
            .iter()
            .position(|document| document.id == document_id)
        else {
            return;
        };
        let previous_active = self.active_document;
        if self.active_request_document == Some(document_id) {
            self.cancel_request(cx);
        }
        if self.documents.len() <= 1 {
            self.new_document(window, cx);
        }
        self.documents.remove(index);
        for tab in &mut self.request_tabs {
            if tab.document_id == document_id
                && let Some(task) = tab.active_request.take()
            {
                task.abort();
            }
        }
        self.request_tabs
            .retain(|tab| tab.document_id != document_id);
        if self
            .active_request_tab
            .is_some_and(|tab_id| !self.request_tabs.iter().any(|tab| tab.id == tab_id))
        {
            self.active_request_tab = None;
        }
        self.active_document = if index < previous_active {
            previous_active.saturating_sub(1)
        } else if index == previous_active {
            index.min(self.documents.len().saturating_sub(1))
        } else {
            previous_active.min(self.documents.len().saturating_sub(1))
        };
        self.status = ui_text(&self.settings.ui_language, "Closed document");
        self.persist_workspace();
        self.persist_drafts(cx);
        cx.notify();
    }

    pub(super) fn close_tabs_except(
        &mut self,
        keep_ids: HashSet<u64>,
        active_id: u64,
        cx: &mut Context<Self>,
    ) {
        let Some(active_index) = self
            .documents
            .iter()
            .position(|document| document.id == active_id)
        else {
            return;
        };
        let mut keep_after_close = keep_ids;
        let mut skipped_dirty = 0usize;
        let mut closing_ids = HashSet::new();
        for document in &self.documents {
            if !keep_after_close.contains(&document.id) {
                if document.dirty {
                    keep_after_close.insert(document.id);
                    skipped_dirty += 1;
                } else {
                    closing_ids.insert(document.id);
                }
            }
        }
        if closing_ids.is_empty() {
            if skipped_dirty > 0 {
                self.status = ui_text(
                    &self.settings.ui_language,
                    "Save or discard unsaved tabs before closing them together",
                );
                cx.notify();
            }
            return;
        }
        if self
            .active_request_document
            .is_some_and(|document_id| closing_ids.contains(&document_id))
        {
            self.cancel_request(cx);
        }
        self.documents
            .retain(|document| keep_after_close.contains(&document.id));
        for tab in &mut self.request_tabs {
            if !keep_after_close.contains(&tab.document_id)
                && let Some(task) = tab.active_request.take()
            {
                task.abort();
            }
        }
        self.request_tabs
            .retain(|tab| keep_after_close.contains(&tab.document_id));
        if self
            .active_request_tab
            .is_some_and(|tab_id| !self.request_tabs.iter().any(|tab| tab.id == tab_id))
        {
            self.active_request_tab = None;
        }
        self.active_document = self
            .documents
            .iter()
            .position(|document| document.id == active_id)
            .unwrap_or(active_index.min(self.documents.len().saturating_sub(1)));
        self.status = if skipped_dirty > 0 {
            ui_text_with(
                &self.settings.ui_language,
                "Closed clean tabs; {count} unsaved tab(s) kept open",
                &[("{count}", &skipped_dirty.to_string())],
            )
        } else {
            ui_text(&self.settings.ui_language, "Closed other documents")
        };
        self.persist_workspace();
        self.persist_drafts(cx);
        cx.notify();
    }

    pub(super) fn close_other_tabs(&mut self, document_id: u64, cx: &mut Context<Self>) {
        self.close_tabs_except(HashSet::from([document_id]), document_id, cx);
    }

    pub(super) fn close_tabs_to_right(&mut self, document_id: u64, cx: &mut Context<Self>) {
        let Some(index) = self
            .documents
            .iter()
            .position(|document| document.id == document_id)
        else {
            return;
        };
        let keep_ids = self.documents[..=index]
            .iter()
            .map(|document| document.id)
            .collect();
        self.close_tabs_except(keep_ids, document_id, cx);
    }

    pub(super) fn add_recent_file(&mut self, path: PathBuf) {
        self.settings.recent_files.retain(|recent| recent != &path);
        self.settings.recent_files.insert(0, path);
        self.settings.recent_files.truncate(12);
    }

    pub(super) fn persist_workspace(&mut self) {
        self.settings.open_files = self
            .documents
            .iter()
            .filter_map(|document| document.path.clone())
            .collect();
        self.settings.active_file = self.active().and_then(|document| document.path.clone());
        save_settings(&self.settings);
    }

    // ---- next extracted chunk ----
    pub(super) fn new_document(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.add_document(
            "Untitled API".to_string(),
            None,
            STARTER_DOCUMENT.to_string(),
            "yaml",
            window,
            cx,
        );
        self.status = "Created new document".to_string();
    }
}
