use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fs,
    io::Write,
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use directories::ProjectDirs;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::{
    InteractiveElement as _, StatefulInteractiveElement as _,
    base::input::{Diagnostic, DiagnosticSeverity, Position, TabSize},
    component::{
        Disableable as _, Icon, Selectable as _, Sizable as _, WindowExt as _,
        alert::Alert,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        clipboard::Clipboard,
        dialog::{DialogAction, DialogClose, DialogFooter},
        h_flex,
        input::{
            Backspace, Delete, Editor, EditorState, Enter, IndentInline, Input, InputEvent,
            InputState, MoveDown, MoveEnd, MoveHome, MoveLeft, MovePageDown, MovePageUp, MoveRight,
            MoveUp, OutdentInline, Redo, Undo,
        },
        kbd::Kbd,
        menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem},
        resizable::{ResizableState, h_resizable, resizable_panel},
        switch::Switch,
        text::TextView,
        theme::{ActiveTheme as _, Theme},
        v_flex, window_corner_radii,
    },
    prelude::FluentBuilder as _,
    *,
};
use notify::Watcher as _;
use serde::{Deserialize, Serialize};

use crate::{
    api::{self, ApiInfo, AuthInput, Operation, RequestExtras},
    design::{
        breakpoint, chrome, motion, opacity, overlay, space, text as type_scale,
        welcome as welcome_layout,
    },
    formats::{
        bundle_document_contents, convert_document, convert_swagger2_document, file_stem,
        format_document_contents_with_indent, has_yaml_comments, language_for_path,
        language_from_string, language_from_string_checked,
    },
    grpc,
    i18n::{ui_text, ui_text_with},
    openapi_lsp::{
        OpenApiCompletionProvider, OpenApiDefinitionProvider, OpenApiFormatCodeActionProvider,
        OpenApiHoverProvider, OpenApiSymbolAtLine, find_line_for_pointer_with_locations,
        find_symbol_at_line_with_locations,
    },
    proto::{self, ProtoModel},
    proto_lsp::{ProtoCompletionProvider, ProtoHoverProvider},
    response::{parse_response, response_status_and_elapsed},
    spec::{self, Format, SpecDocument},
    theme::{ThemePreset, apply_theme_preset},
    ui::{
        RESPONSE_BODY_PREVIEW_CHAR_LIMIT, app_logo_image, code_block, empty_state,
        example_code_block, method_badge, method_color, micro_label, page_title, pane_hint,
        pane_hint_row, panel_card, parameter_row, request_body_media_types, required_badge,
        response_body_preview, response_code_block, response_copy_buttons, response_status_chips,
        schema_node_has_children, section_label_owned, selected_request_content_type, settings_row,
        settings_section_header, status_chip, status_color, tab_label_color, tab_shell,
        tabular_numbers, visible_schema_tree_lines,
    },
    window_controls::{
        TabCloseButtonPosition, WindowControl, WindowControlsLayout, WindowControlsPosition,
        resolve_tab_close_position, resolve_window_controls_layout, system_window_controls_layout,
    },
};

const WORKSPACE_CONTEXT: &str = "ApiaryWorkspace";
const STARTER_DOCUMENT: &str =
    "openapi: 3.1.0\ninfo:\n  title: Untitled API\n  version: 1.0.0\npaths: {}\n";
const SAMPLE_DOCUMENT: &str = "openapi: 3.1.0\ninfo:\n  title: Pet Store\n  version: 1.0.0\n  description: A small API to explore endpoint documentation and schemas.\nservers:\n  - url: https://petstore.example.com\npaths:\n  /pets:\n    get:\n      summary: List pets\n      tags: [Pets]\n      parameters:\n        - name: limit\n          in: query\n          required: false\n          schema:\n            type: integer\n            default: 20\n      responses:\n        '200':\n          description: A page of pets\n          content:\n            application/json:\n              schema:\n                type: array\n                items:\n                  $ref: '#/components/schemas/Pet'\ncomponents:\n  schemas:\n    Pet:\n      type: object\n      required: [id, name]\n      properties:\n        id:\n          type: integer\n        name:\n          type: string\n";
const TRY_IT_RESPONSE_LIMIT: usize = 1024 * 1024;
const URL_IMPORT_RESPONSE_LIMIT: usize = 5 * 1024 * 1024;
const SCHEMA_PAGE_SIZE: usize = 100;
/// Ambiguous-mapping wait before held keys execute as typed.
const VIM_TIMEOUT: Duration = Duration::from_millis(1000);
const EDITOR_FONT_SIZE_MIN: u8 = 10;
const EDITOR_FONT_SIZE_MAX: u8 = 24;
const EDITOR_FONT_SIZE_PRESETS: [u8; 4] = [12, 14, 16, 18];
const EDITOR_LINE_SPACING_MIN: u8 = 100;
const EDITOR_LINE_SPACING_MAX: u8 = 200;
static TEMP_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Formats a `reqwest::Error` without exposing the request URL (which may
/// contain sensitive query parameters) while preserving the underlying error
/// cause chain (TLS, DNS, proxy, connection refused, etc.).
fn format_reqwest_error(error: reqwest::Error) -> String {
    let error = error.without_url();
    let mut message = error.to_string();
    let mut source = std::error::Error::source(&error);
    while let Some(cause) = source {
        let part = cause.to_string();
        if !part.is_empty() && !message.contains(&part) {
            message.push_str(": ");
            message.push_str(&part);
        }
        source = cause.source();
    }
    message
}

async fn read_bounded_response(
    mut response: reqwest::Response,
    limit: usize,
) -> Result<(Vec<u8>, bool), String> {
    let mut body = Vec::with_capacity(limit.min(64 * 1024));
    while let Some(chunk) = response.chunk().await.map_err(format_reqwest_error)? {
        if append_bounded_chunk(&mut body, &chunk, limit) {
            return Ok((body, true));
        }
    }
    Ok((body, false))
}

fn append_bounded_chunk(body: &mut Vec<u8>, chunk: &[u8], limit: usize) -> bool {
    let available = limit.saturating_sub(body.len());
    let copied = available.min(chunk.len());
    body.extend_from_slice(&chunk[..copied]);
    copied < chunk.len()
}

fn atomic_write_with_mode(path: &Path, contents: &[u8], private: bool) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let (temporary_path, mut file) = loop {
        let sequence = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temporary_path = parent.join(format!(".apiary-{}-{sequence}.tmp", std::process::id()));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if private {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        #[cfg(not(unix))]
        let _ = private;
        match options.open(&temporary_path) {
            Ok(file) => break (temporary_path, file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };
    let result = (|| {
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        #[cfg(unix)]
        if !private && let Ok(meta) = fs::metadata(path) {
            let _ = fs::set_permissions(&temporary_path, meta.permissions());
        }
        #[cfg(windows)]
        {
            if path.exists() {
                let backup_seq = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
                let backup_path =
                    parent.join(format!(".apiary-{}-{backup_seq}.bak", std::process::id()));
                fs::rename(path, &backup_path)?;
                match fs::rename(&temporary_path, path) {
                    Ok(()) => {
                        let _ = fs::remove_file(&backup_path);
                        return Ok(());
                    }
                    Err(error) => {
                        let _ = fs::rename(&backup_path, path);
                        return Err(error);
                    }
                }
            }
        }
        fs::rename(&temporary_path, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary_path);
    }
    result
}

fn atomic_write(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    atomic_write_with_mode(path, contents, false)
}

pub(super) fn atomic_write_private(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    atomic_write_with_mode(path, contents, true)
}

actions!(
    apiary,
    [
        NewDocument,
        OpenDocument,
        OpenUrl,
        ImportCurl,
        SaveDocument,
        SaveDocumentAs,
        ExportJson,
        ExportYaml,
        ConvertToJson,
        ConvertToYaml,
        ConvertSwagger2,
        BundleExternalRefs,
        CloseDocument,
        FormatDocument,
        ValidateDocument,
        ValidateRemoteRefs,
        SearchDocument,
        FindReplace,
        SendActiveRequest,
        NextTab,
        PrevTab,
        TogglePreview,
        ToggleProblems,
        ToggleTheme,
        ShowSettings,
        LoadSample,
        ShowAbout,
        OpenQuickJump,
        DismissOverlay,
        ShowShortcuts,
        FocusEditorPane,
        FocusPreviewPane,
        SplitPanes,
    ]
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PaneLayout {
    Split,
    Editor,
    Preview,
}

fn should_send_escape_to_vim(vim_mode: bool, overlay_open: bool) -> bool {
    vim_mode && !overlay_open
}

fn is_preview_visible(
    pane_layout: PaneLayout,
    show_preview: bool,
    welcome_screen: bool,
    narrow_window: bool,
) -> bool {
    match pane_layout {
        PaneLayout::Split => !welcome_screen && show_preview && !narrow_window,
        PaneLayout::Editor => false,
        PaneLayout::Preview => !welcome_screen,
    }
}

fn toggle_preview_layout(
    pane_layout: PaneLayout,
    show_preview: bool,
    welcome_screen: bool,
    narrow_window: bool,
) -> (PaneLayout, bool) {
    let preview_visible =
        is_preview_visible(pane_layout, show_preview, welcome_screen, narrow_window);
    if narrow_window {
        (
            if preview_visible {
                PaneLayout::Editor
            } else {
                PaneLayout::Preview
            },
            show_preview,
        )
    } else if preview_visible {
        (PaneLayout::Editor, false)
    } else {
        (PaneLayout::Split, true)
    }
}

/// Key suffixes after the platform modifier. The binding registration and
/// every shortcut hint read these, so the keys shown can never drift from
/// the keys actually bound.
mod shortcut_key {
    pub const NEW_DOCUMENT: &str = "n";
    pub const OPEN_FILE: &str = "o";
    pub const SAVE: &str = "s";
    pub const SAVE_AS: &str = "shift-s";
    pub const CLOSE_DOCUMENT: &str = "w";
    pub const FORMAT: &str = "alt-f";
    pub const VALIDATE: &str = "alt-v";
    pub const SEARCH: &str = "f";
    pub const FIND_REPLACE: &str = "h";
    pub const SEND_REQUEST: &str = "enter";
    pub const NEXT_TAB: &str = "tab";
    pub const PREV_TAB: &str = "shift-tab";
    pub const TOGGLE_PREVIEW: &str = "alt-p";
    pub const QUICK_JUMP: &str = "k";
    pub const SETTINGS: &str = ",";

    pub const fn platform(is_mac: bool, suffix: &str) -> &'static str {
        match (is_mac, suffix.as_bytes()) {
            (true, b"n") => "cmd-n",
            (false, b"n") => "ctrl-n",
            (true, b"o") => "cmd-o",
            (false, b"o") => "ctrl-o",
            (true, b"s") => "cmd-s",
            (false, b"s") => "ctrl-s",
            (true, b"shift-s") => "cmd-shift-s",
            (false, b"shift-s") => "ctrl-shift-s",
            (true, b"w") => "cmd-w",
            (false, b"w") => "ctrl-w",
            (true, b"alt-f") => "cmd-alt-f",
            (false, b"alt-f") => "ctrl-alt-f",
            (true, b"alt-v") => "cmd-alt-v",
            (false, b"alt-v") => "ctrl-alt-v",
            (true, b"f") => "cmd-f",
            (false, b"f") => "ctrl-f",
            (true, b"h") => "cmd-h",
            (false, b"h") => "ctrl-h",
            (true, b"enter") => "cmd-enter",
            (false, b"enter") => "ctrl-enter",
            (true, b"tab") => "cmd-tab",
            (false, b"tab") => "ctrl-tab",
            (true, b"shift-tab") => "cmd-shift-tab",
            (false, b"shift-tab") => "ctrl-shift-tab",
            (true, b"alt-p") => "cmd-alt-p",
            (false, b"alt-p") => "ctrl-alt-p",
            (true, b"k") => "cmd-k",
            (false, b"k") => "ctrl-k",
            (true, b"shift-p") => "cmd-shift-p",
            (false, b"shift-p") => "ctrl-shift-p",
            (true, b",") => "cmd-,",
            (false, b",") => "ctrl-,",
            _ => "",
        }
    }
}

const SHORTCUT_GROUPS: [(&str, &[(&str, &str)]); 4] = [
    (
        "File",
        &[
            ("New document", shortcut_key::NEW_DOCUMENT),
            ("Open file", shortcut_key::OPEN_FILE),
            ("Save", shortcut_key::SAVE),
            ("Save as", shortcut_key::SAVE_AS),
            ("Close tab", shortcut_key::CLOSE_DOCUMENT),
        ],
    ),
    (
        "Editor",
        &[
            ("Format document", shortcut_key::FORMAT),
            ("Search", shortcut_key::SEARCH),
            ("Find and replace", shortcut_key::FIND_REPLACE),
            ("Validate API", shortcut_key::VALIDATE),
        ],
    ),
    (
        "Navigation",
        &[
            ("Quick jump", shortcut_key::QUICK_JUMP),
            ("Toggle preview", shortcut_key::TOGGLE_PREVIEW),
            ("Next tab", shortcut_key::NEXT_TAB),
            ("Previous tab", shortcut_key::PREV_TAB),
            ("Settings", shortcut_key::SETTINGS),
        ],
    ),
    ("Request", &[("Send request", shortcut_key::SEND_REQUEST)]),
];

/// Human-readable form of a binding suffix: `shift-s` → `Shift+S`.
fn shortcut_display(keys: &str) -> String {
    keys.split('-')
        .map(|part| match part {
            "shift" => "Shift".to_string(),
            "alt" => "Alt".to_string(),
            "ctrl" => "Ctrl".to_string(),
            "cmd" => "Cmd".to_string(),
            "enter" => "Enter".to_string(),
            "tab" => "Tab".to_string(),
            key => key.to_uppercase(),
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PreviewScrollTarget {
    Operation(usize),
    Schema(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PreviewLocation {
    Operation {
        document_id: u64,
        operation_index: usize,
        label: String,
    },
    Schema {
        document_id: u64,
        name: String,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum PreviewSection {
    #[default]
    Endpoints,
    Schemas,
    History,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SettingsSection {
    #[default]
    Appearance,
    Interface,
    Editor,
    Requests,
    Advanced,
}

/// What the latest OpenAPI validation for a document concluded. Both the
/// editor toolbar and the status bar render from this, so they can never
/// disagree or show a stale "valid" check.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ValidationState {
    /// Never validated since the document was opened.
    #[default]
    Idle,
    /// Debounced analysis is queued or running.
    Pending,
    /// The last analysis parsed the document with no problems.
    Valid,
    /// The last analysis found problems (parse errors included).
    Problems,
    /// The document exceeds the validation size limit, so nothing ran.
    Skipped,
    /// The background analysis failed to run.
    Failed,
}

impl ValidationState {
    fn is_pending(self) -> bool {
        matches!(self, Self::Pending)
    }
}

struct Document {
    id: u64,
    title: String,
    path: Option<PathBuf>,
    language: &'static str,
    editor: Entity<EditorState>,
    vim_engine: VimEngine,
    saved_contents: String,
    dirty: bool,
    external_change: bool,
    diagnostics: Vec<Diagnostic>,
    spec_diagnostics: Vec<spec::Diagnostic>,
    spec_locations: HashMap<String, spec::SourceRange>,
    is_swagger2: bool,
    /// The active document is a GraphQL schema (SDL or introspection result).
    is_graphql: bool,
    /// SDL schema fetched from an endpoint and attached to this document.
    /// Shared with the editor providers so completions see it immediately.
    attached_schema: Rc<RefCell<Option<String>>>,
    /// Endpoint the attached schema was fetched from.
    attached_schema_source: Option<String>,
    spec_document: Option<SpecDocument>,
    api_info: Option<ApiInfo>,
    operations: Vec<Operation>,
    /// Compiled protobuf model for `.proto` documents.
    proto_model: Option<ProtoModel>,
    /// Descriptors came from server reflection, so the editor text is not the source of truth.
    reflected: bool,
    selected_operation: usize,
    expanded_operations: HashSet<usize>,
    collapsed_tags: HashSet<String>,
    try_it_open: bool,
    collapsed_schemas: HashSet<String>,
    collapsed_schema_nodes: HashSet<String>,
    schema_display_limit: usize,
    validation_generation: u64,
    /// Latest validation outcome; `Pending` while a debounced run is in flight.
    validation_state: ValidationState,
    /// Search matches published by the Vim engine (`/`, `?`, `n`, `N`).
    vim_search_matches: Vec<Range<usize>>,
    vim_search_current: Option<Range<usize>>,
    /// Vim undo units over the editor's native history.
    vim_undo: VimUndoState,
    /// Engine options mirrored into the editor as of the last Vim key.
    vim_options: VimOptions,
    /// Rows of an active block-insert session, with their painted cursors.
    vim_block_insert: Option<VimBlockInsert>,
    _subscription: Subscription,
    _observation: Subscription,
    _blur_subscription: Subscription,
}

fn default_draft_dirty() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct DocumentDraft {
    path: Option<PathBuf>,
    title: String,
    language: String,
    contents: String,
    #[serde(default = "default_draft_dirty")]
    dirty: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attached_schema: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attached_schema_source: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct RequestHistoryEntry {
    method: String,
    url: String,
    status: String,
    timestamp: u64,
    operation_path: String,
    server_url: String,
    content_type: String,
    query_params: Vec<(String, String)>,
    headers: Vec<(String, String)>,
    body_preview: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SettingsFeedback {
    is_error: bool,
    message: String,
}

impl SettingsFeedback {
    fn success(message: impl Into<String>) -> Self {
        Self {
            is_error: false,
            message: message.into(),
        }
    }

    fn error(message: impl Into<String>) -> Self {
        Self {
            is_error: true,
            message: message.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum RequestSection {
    #[default]
    Params,
    Body,
    Headers,
    Auth,
    Cookies,
    Vars,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum FormFieldKind {
    #[default]
    Text,
    File,
}

struct RequestFormRow {
    name_input: Entity<InputState>,
    value_input: Entity<InputState>,
    kind: FormFieldKind,
    file_path: Option<PathBuf>,
    enabled: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum RequestResponseSection {
    #[default]
    Response,
    Headers,
    Contract,
    Timeline,
}

/// Which view renders the response body in the request tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ResponseBodyView {
    /// Syntax-highlighted body in the read-only editor.
    #[default]
    Pretty,
    /// Unformatted body in the read-only editor.
    Raw,
    /// Collapsible JSON tree with per-node copy.
    Tree,
}

struct RequestParamRow {
    location: String,
    name: String,
    name_input: Option<Entity<InputState>>,
    value_input: Entity<InputState>,
    enabled: bool,
    custom: bool,
}

struct RequestHeaderRow {
    name_input: Entity<InputState>,
    value_input: Entity<InputState>,
    enabled: bool,
}

/// gRPC state layered on a request tab whose operation came from a `.proto` document.
struct GrpcTabState {
    method_path: String,
    input_type: String,
    /// The method accepts a stream of request messages (client/bidi streaming).
    client_streaming: bool,
    outcome: Option<crate::grpc::GrpcOutcome>,
    /// Outgoing sender while a client/bidi stream is open.
    outgoing: Option<tokio::sync::mpsc::UnboundedSender<prost_reflect::DynamicMessage>>,
    sent_messages: usize,
    received_messages: usize,
    /// Messages staged for the next batch on an open client/bidi stream.
    queued_messages: Vec<String>,
    /// Per-tab deadline; empty uses the configured request timeout.
    deadline_input: Entity<InputState>,
}

struct RequestTab {
    id: u64,
    document_id: u64,
    operation_index: usize,
    method: String,
    operation_path: String,
    summary: String,
    section: RequestSection,
    response_section: RequestResponseSection,
    server_input: Entity<InputState>,
    server_var_inputs: Vec<(String, Entity<InputState>)>,
    params: Vec<RequestParamRow>,
    headers: Vec<RequestHeaderRow>,
    form_rows: Vec<RequestFormRow>,
    body_input: Entity<EditorState>,
    /// GraphQL variables editor; only present for GraphQL operations.
    variables_input: Option<Entity<EditorState>>,
    /// HTTP method used to send GraphQL operations (`POST` or `GET`).
    graphql_method: String,
    /// Adds `extensions.persistedQuery` to GraphQL envelopes.
    persisted_query: bool,
    /// Last computed persisted-query hash, shown next to the toggle.
    persisted_query_hash: Option<String>,
    /// Full envelope kept for the retry after `PersistedQueryNotFound`.
    persisted_query_fallback: Option<String>,
    /// Envelope to use for the next send instead of the editor contents.
    persisted_query_retry: Option<String>,
    response_input: Entity<EditorState>,
    content_type: String,
    auth_mode: String,
    auth_name_input: Entity<InputState>,
    bearer_input: Entity<InputState>,
    oauth_token_url_input: Entity<InputState>,
    oauth_client_id_input: Entity<InputState>,
    oauth_client_secret_input: Entity<InputState>,
    oauth_scope_input: Entity<InputState>,
    oauth_fetching: bool,
    oauth_feedback: Option<(bool, String)>,
    response_view: ResponseBodyView,
    /// Cache key for the last text pushed into `response_input` to avoid per-frame JSON formatting.
    response_editor_sync_key: Option<(u64, ResponseBodyView, usize, usize)>,
    /// Expansion overrides for the JSON response tree, keyed by JSON pointer.
    json_tree_state: HashMap<String, bool>,
    allow_adhoc_body: bool,
    editing_server_url: bool,
    raw_response_body: String,
    request_result: String,
    request_validation_message: String,
    request_snippets: Vec<(&'static str, String)>,
    active_request: Option<tokio::task::JoinHandle<()>>,
    request_generation: u64,
    contract_report: Option<api::ResponseContractReport>,
    is_sse: bool,
    sse_streaming: bool,
    sse_events: Vec<api::SseEvent>,
    sse_bytes: usize,
    sse_truncated: bool,
    /// Set when the tab targets a gRPC method instead of an HTTP operation.
    grpc: Option<GrpcTabState>,
    _subscriptions: Vec<Subscription>,
}

#[derive(Clone)]
pub(crate) struct RequestParamRowView {
    index: usize,
    location: String,
    name: String,
    enabled: bool,
    custom: bool,
    required: bool,
    description: String,
    enum_values: Vec<String>,
    value: String,
    name_input: Option<Entity<InputState>>,
    value_input: Entity<InputState>,
    /// `(base, index)` when this row is an item of an expanded list argument.
    list_item: Option<(String, usize)>,
    /// The row itself is a list argument that has not been expanded yet.
    is_list: bool,
}

pub struct Workspace {
    documents: Vec<Document>,
    active_document: usize,
    window_controls_layout: WindowControlsLayout,
    pending_window_close_discards: HashSet<u64>,
    title_bar_drag_origin: Option<Point<Pixels>>,
    next_document_id: u64,
    pending_documents: Vec<(String, Option<PathBuf>, String, &'static str)>,
    /// Reflected proto models waiting for the next render to become documents.
    pending_reflected_documents: Vec<(String, ProtoModel)>,
    url_input: Entity<InputState>,
    body_input: Entity<EditorState>,
    selected_content_type: String,
    bearer_input: Entity<InputState>,
    auth_mode: String,
    auth_name_input: Entity<InputState>,
    operation_filter: Entity<InputState>,
    schema_filter: Entity<InputState>,
    endpoint_list_filter: Entity<InputState>,
    expanded_used_by_schemas: HashSet<(u64, String)>,
    preview_section: PreviewSection,
    method_filter: String,
    deprecated_only: bool,
    diagnostics_open: bool,
    request_validation_message: String,
    focused_schema: Option<String>,
    preview_nav_history: Vec<PreviewLocation>,
    preview_scroll_handle: ScrollHandle,
    endpoint_list_scroll_handle: UniformListScrollHandle,
    pending_preview_scroll: Option<PreviewScrollTarget>,
    pending_preview_scroll_passes: u8,
    follow_cursor: bool,
    last_followed_line: Option<(u64, u32)>,
    expanded_api_description: bool,
    document_auth_presets: HashMap<u64, (String, String, String)>,
    quick_jump_open: bool,
    quick_jump_input: Entity<InputState>,
    quick_jump_selected: usize,
    quick_jump_scroll_handle: ScrollHandle,
    problems_filter: Entity<InputState>,
    problems_severity_filter: Option<spec::Severity>,
    recent_files_exist_cache: HashMap<PathBuf, bool>,
    settings_preview_editor: Entity<EditorState>,
    shortcuts_open: bool,
    pane_layout: PaneLayout,
    welcome_screen: bool,
    validation_limit_input: Entity<InputState>,
    timeout_input: Entity<InputState>,
    proto_include_input: Entity<InputState>,
    vim_timeout_input: Entity<InputState>,
    editor_font_size_input: Entity<InputState>,
    editor_zoom_scroll_accum: f32,
    editor_line_spacing_input: Entity<InputState>,
    ui_font_family_input: Entity<InputState>,
    editor_font_family_input: Entity<InputState>,
    settings_search_input: Entity<InputState>,
    settings_theme_filter: Entity<InputState>,
    settings_theme_show_all: bool,
    /// `None` = all themes, `Some(true)` = dark only, `Some(false)` = light only.
    settings_theme_mode_filter: Option<bool>,
    /// Keeps the settings page reactive to its filter/search inputs and
    /// auto-applies numeric fields on Enter/blur.
    _settings_subscriptions: Vec<Subscription>,
    settings_feedback: Option<SettingsFeedback>,
    settings_tab_open: bool,
    settings_tab_active: bool,
    settings_section: SettingsSection,
    runtime: tokio::runtime::Handle,
    http_client: reqwest::Client,
    localhost_insecure_client: reqwest::Client,
    streaming_http_client: reqwest::Client,
    localhost_insecure_streaming_client: reqwest::Client,
    env_var_name_input: Entity<InputState>,
    env_var_value_input: Entity<InputState>,
    new_env_name_input: Entity<InputState>,
    cookie_jar: api::CookieJar,
    new_cookie_domain_input: Entity<InputState>,
    new_cookie_name_input: Entity<InputState>,
    new_cookie_value_input: Entity<InputState>,
    response_headers_filter: Entity<InputState>,
    request_sidebar_collapsed: bool,
    settings: AppSettings,
    file_watcher: Option<notify::RecommendedWatcher>,
    watched_directories: HashSet<PathBuf>,
    draft_save_generation: u64,
    status: String,
    request_result: String,
    response_body_expanded: bool,
    request_snippet: String,
    request_history: Vec<RequestHistoryEntry>,
    request_generation: u64,
    active_request: Option<tokio::task::JoinHandle<()>>,
    active_request_document: Option<u64>,
    active_request_operation: Option<usize>,
    request_result_document: Option<u64>,
    request_result_operation: Option<usize>,
    request_tabs: Vec<RequestTab>,
    active_request_tab: Option<u64>,
    next_request_tab_id: u64,
    request_main_state: Entity<ResizableState>,
    _request_main_observation: Subscription,
    selected_response_content_types: HashMap<(u64, usize, String), String>,
    workspace_main_state: Entity<ResizableState>,
    _workspace_main_observation: Subscription,
    focus_handle: FocusHandle,
    connection_details_open: bool,
    hovered_document_tab: Option<u64>,
    hovered_operation: Option<(u64, usize)>,
    problems_drag_origin: Option<(Point<Pixels>, f32)>,
    preview_split_save_generation: u64,
    shortcuts_focus_handle: FocusHandle,
    vim_globals: SharedGlobals,
    /// Deadline for the Vim error-bell flash.
    vim_bell_until: Option<Instant>,
    /// Generation counter that cancels a stale ambiguous-mapping timer.
    vim_timeout_generation: u64,
    /// A mapping timer expired; resolve it on the next frame that has a window.
    vim_timeout_due: bool,
    /// Last Vim status message, shown on the prompt row with a timeout.
    vim_message: Option<VimMessage>,
    /// Cached title last passed to `window.set_window_title`.
    last_window_title: String,
    /// Whether the Windows `WM_CLOSE` handler has been installed on the window.
    windows_close_hook_installed: bool,
}

const AUTH_MODES: [&str; 6] = ["none", "bearer", "basic", "header", "query", "cookie"];

fn auth_mode_value(mode: &str) -> &'static str {
    match mode.trim().to_ascii_lowercase().as_str() {
        "bearer" => "bearer",
        "basic" => "basic",
        "header" => "header",
        "query" => "query",
        "cookie" => "cookie",
        _ => "none",
    }
}

fn auth_mode_label(mode: &str) -> &'static str {
    match auth_mode_value(mode) {
        "bearer" => "Bearer token",
        "basic" => "Basic auth",
        "header" => "API key · header",
        "query" => "API key · query",
        "cookie" => "API key · cookie",
        _ => "No authentication",
    }
}

fn auth_field_placeholders(mode: &str) -> (&'static str, &'static str) {
    match auth_mode_value(mode) {
        "bearer" => ("Bearer token (memory only)", "API-key name"),
        "basic" => ("username:password (memory only)", "API-key name"),
        "header" => ("API-key value (memory only)", "Header name"),
        "query" => ("API-key value (memory only)", "Query parameter name"),
        "cookie" => ("API-key value (memory only)", "Cookie name"),
        _ => ("Credential value (memory only)", "API-key name"),
    }
}

fn utc_date_from_timestamp(timestamp: u64) -> String {
    let days = (timestamp / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    if month <= 2 {
        year += 1;
    }
    format!("{year:04}-{month:02}-{day:02}")
}

fn relative_history_time(timestamp: u64, now: u64, language: &str) -> String {
    if timestamp == 0 {
        return String::new();
    }
    if timestamp >= now {
        return ui_text(language, "just now");
    }
    let elapsed = now - timestamp;
    if elapsed < 60 {
        return ui_text(language, "just now");
    }
    if elapsed < 3_600 {
        let minutes = elapsed / 60;
        return ui_text_with(
            language,
            "{count} min ago",
            &[("{count}", &minutes.to_string())],
        );
    }
    if elapsed < 86_400 {
        let hours = elapsed / 3_600;
        return ui_text_with(
            language,
            "{count} h ago",
            &[("{count}", &hours.to_string())],
        );
    }
    let days = elapsed / 86_400;
    if days < 30 {
        return ui_text_with(language, "{count} d ago", &[("{count}", &days.to_string())]);
    }
    utc_date_from_timestamp(timestamp)
}

fn parameter_seed_value(parameter: &api::Parameter) -> String {
    let value = parameter
        .example
        .as_ref()
        .or_else(|| parameter.schema.get("default"));
    match value {
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(other) => serde_json::to_string(other).unwrap_or_default(),
        None => String::new(),
    }
}

fn request_parameter_value(schema: &serde_json::Value, raw: &str) -> serde_json::Value {
    let trimmed = raw.trim();
    match schema.get("type").and_then(serde_json::Value::as_str) {
        Some("integer") => trimmed
            .parse::<i64>()
            .map(|value| serde_json::json!(value))
            .unwrap_or_else(|_| serde_json::Value::String(trimmed.to_string())),
        Some("number") => trimmed
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map(serde_json::Value::Number)
            .unwrap_or_else(|| serde_json::Value::String(trimmed.to_string())),
        Some("boolean") => trimmed
            .parse::<bool>()
            .map(|value| serde_json::json!(value))
            .unwrap_or_else(|_| serde_json::Value::String(trimmed.to_string())),
        Some("array" | "object") => serde_json::from_str(trimmed)
            .unwrap_or_else(|_| serde_json::Value::String(trimmed.to_string())),
        _ => serde_json::Value::String(raw.to_string()),
    }
}

fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// (operations, schemas) counts for the bundled Pet Store sample,
/// computed once from `SAMPLE_DOCUMENT` for the welcome screen card.
fn sample_stats() -> (usize, usize) {
    static STATS: OnceLock<(usize, usize)> = OnceLock::new();
    *STATS.get_or_init(|| {
        let Ok(value) = serde_yaml::from_str::<serde_json::Value>(SAMPLE_DOCUMENT) else {
            return (0, 0);
        };
        let operations = value
            .get("paths")
            .and_then(serde_json::Value::as_object)
            .map(|paths| {
                paths
                    .values()
                    .map(|item| item.as_object().map(|methods| methods.len()).unwrap_or(0))
                    .sum()
            })
            .unwrap_or(0);
        let schemas = api::api_info(&value).schemas.len();
        (operations, schemas)
    })
}

fn encode_path_segment(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char)
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

fn request_url_preview(
    server: &str,
    path: &str,
    entries: &[(String, String, String, bool)],
) -> String {
    let mut resolved_path = path.to_string();
    for (location, name, value, enabled) in entries {
        if *enabled && location == "path" && !value.trim().is_empty() {
            resolved_path =
                resolved_path.replace(&format!("{{{name}}}"), &encode_path_segment(value.trim()));
        }
    }
    let base = server.trim().trim_end_matches('/');
    let mut url = if base.is_empty() {
        resolved_path.clone()
    } else if resolved_path.is_empty() {
        base.to_string()
    } else if resolved_path.starts_with('/') {
        format!("{base}{resolved_path}")
    } else {
        format!("{base}/{resolved_path}")
    };
    let query = entries
        .iter()
        .filter(|(location, name, _, enabled)| {
            *enabled && location == "query" && !name.trim().is_empty()
        })
        .map(|(_, name, value, _)| {
            format!(
                "{}={}",
                url::form_urlencoded::byte_serialize(name.trim().as_bytes()).collect::<String>(),
                url::form_urlencoded::byte_serialize(value.as_bytes()).collect::<String>()
            )
        })
        .collect::<Vec<_>>();
    if !query.is_empty() {
        url.push('?');
        url.push_str(&query.join("&"));
    }
    url
}

fn request_body_example(
    operation: &Operation,
    schemas: &[(String, serde_json::Value)],
    content_type: &str,
) -> Option<String> {
    let media = operation
        .request_body
        .as_ref()?
        .get("content")?
        .as_object()?
        .get(content_type)?
        .clone();
    let example = api::media_type_example(&media, schemas)?;
    Some(api::format_example_for_media_type(
        content_type,
        &example,
        media.get("schema"),
    ))
}

fn observe_request_input(
    input: &Entity<InputState>,
    cx: &mut Context<Workspace>,
    subscriptions: &mut Vec<Subscription>,
) {
    subscriptions.push(cx.observe(input, |this, _, cx| {
        this.request_validation_message.clear();
        cx.notify();
    }));
}

/// Enter/Space activate a focused custom row, mirroring button semantics.
fn is_activation_key(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_str(), "enter" | "space")
}

fn drafts_path() -> Option<PathBuf> {
    settings_path().map(|path| path.with_file_name("drafts.json"))
}

fn request_history_path() -> Option<PathBuf> {
    settings_path().map(|path| path.with_file_name("request-history.json"))
}

fn load_request_history() -> Vec<RequestHistoryEntry> {
    let Some(path) = request_history_path() else {
        return Vec::new();
    };
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save_request_history(history: &[RequestHistoryEntry]) {
    let Some(path) = request_history_path() else {
        return;
    };
    let Some(parent) = path.parent() else {
        return;
    };
    if let Err(error) = fs::create_dir_all(parent)
        .and_then(|()| serde_json::to_vec_pretty(history).map_err(std::io::Error::other))
        .and_then(|bytes| atomic_write_private(&path, &bytes))
    {
        eprintln!("Could not save request history: {error}");
    }
}

fn load_drafts() -> Vec<DocumentDraft> {
    let Some(path) = drafts_path() else {
        return Vec::new();
    };
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save_drafts(drafts: &[DocumentDraft]) {
    let Some(path) = drafts_path() else {
        return;
    };
    let Some(parent) = path.parent() else {
        return;
    };
    let result = fs::create_dir_all(parent)
        .and_then(|()| serde_json::to_vec(drafts).map_err(std::io::Error::other))
        .and_then(|bytes| atomic_write_private(&path, &bytes));
    if let Err(error) = result {
        eprintln!("Could not save recovery drafts: {error}");
    }
}

pub(crate) fn install_application_commands(cx: &mut App) {
    let is_mac = cx.platform_info().is_mac();
    cx.bind_keys([
        KeyBinding::new(
            shortcut_key::platform(is_mac, shortcut_key::NEW_DOCUMENT),
            NewDocument,
            Some(WORKSPACE_CONTEXT),
        ),
        KeyBinding::new(
            shortcut_key::platform(is_mac, shortcut_key::OPEN_FILE),
            OpenDocument,
            Some(WORKSPACE_CONTEXT),
        ),
        KeyBinding::new(
            shortcut_key::platform(is_mac, shortcut_key::SAVE),
            SaveDocument,
            Some(WORKSPACE_CONTEXT),
        ),
        KeyBinding::new(
            shortcut_key::platform(is_mac, shortcut_key::SAVE_AS),
            SaveDocumentAs,
            Some(WORKSPACE_CONTEXT),
        ),
        KeyBinding::new(
            shortcut_key::platform(is_mac, shortcut_key::CLOSE_DOCUMENT),
            CloseDocument,
            Some(WORKSPACE_CONTEXT),
        ),
        KeyBinding::new(
            shortcut_key::platform(is_mac, shortcut_key::FORMAT),
            FormatDocument,
            Some(WORKSPACE_CONTEXT),
        ),
        KeyBinding::new(
            shortcut_key::platform(is_mac, shortcut_key::VALIDATE),
            ValidateDocument,
            Some(WORKSPACE_CONTEXT),
        ),
        KeyBinding::new(
            shortcut_key::platform(is_mac, shortcut_key::SEARCH),
            SearchDocument,
            Some(WORKSPACE_CONTEXT),
        ),
        KeyBinding::new(
            shortcut_key::platform(is_mac, shortcut_key::FIND_REPLACE),
            FindReplace,
            Some(WORKSPACE_CONTEXT),
        ),
        KeyBinding::new(
            shortcut_key::platform(is_mac, shortcut_key::SEND_REQUEST),
            SendActiveRequest,
            Some(WORKSPACE_CONTEXT),
        ),
        KeyBinding::new(
            shortcut_key::platform(is_mac, shortcut_key::NEXT_TAB),
            NextTab,
            Some(WORKSPACE_CONTEXT),
        ),
        KeyBinding::new(
            shortcut_key::platform(is_mac, shortcut_key::PREV_TAB),
            PrevTab,
            Some(WORKSPACE_CONTEXT),
        ),
        KeyBinding::new(
            shortcut_key::platform(is_mac, shortcut_key::TOGGLE_PREVIEW),
            TogglePreview,
            Some(WORKSPACE_CONTEXT),
        ),
        KeyBinding::new(
            shortcut_key::platform(is_mac, shortcut_key::QUICK_JUMP),
            OpenQuickJump,
            Some(WORKSPACE_CONTEXT),
        ),
        KeyBinding::new(
            shortcut_key::platform(is_mac, "shift-p"),
            OpenQuickJump,
            Some(WORKSPACE_CONTEXT),
        ),
        KeyBinding::new(
            shortcut_key::platform(is_mac, shortcut_key::SETTINGS),
            ShowSettings,
            Some(WORKSPACE_CONTEXT),
        ),
        KeyBinding::new("escape", DismissOverlay, Some(WORKSPACE_CONTEXT)),
    ]);

    cx.set_menus([
        Menu::new("File").items([
            MenuItem::action("New", NewDocument),
            MenuItem::action("Load Pet Store sample", LoadSample),
            MenuItem::action("Open…", OpenDocument),
            MenuItem::action("Open URL…", OpenUrl),
            MenuItem::action("Import cURL…", ImportCurl),
            MenuItem::separator(),
            MenuItem::action("Save", SaveDocument),
            MenuItem::action("Save As…", SaveDocumentAs),
            MenuItem::action("Export JSON…", ExportJson),
            MenuItem::action("Export YAML…", ExportYaml),
            MenuItem::action("Convert to JSON", ConvertToJson),
            MenuItem::action("Convert to YAML", ConvertToYaml),
            MenuItem::separator(),
            MenuItem::action("Close", CloseDocument),
        ]),
        Menu::new("Edit").items([
            MenuItem::action("Undo", Undo),
            MenuItem::action("Redo", Redo),
            MenuItem::action("Format", FormatDocument),
            MenuItem::action("Find", SearchDocument),
            MenuItem::action("Find and replace", FindReplace),
        ]),
        Menu::new("Spec").items([
            MenuItem::action("Validate", ValidateDocument),
            MenuItem::action("Validate with remote references…", ValidateRemoteRefs),
            MenuItem::separator(),
            MenuItem::action("Convert Swagger 2.0 to OpenAPI 3.0", ConvertSwagger2),
            MenuItem::action("Bundle external $refs", BundleExternalRefs),
        ]),
        Menu::new("View").items([
            MenuItem::action("Quick Jump…", OpenQuickJump),
            MenuItem::separator(),
            MenuItem::action("Toggle Preview", TogglePreview),
            MenuItem::action("Focus Editor", FocusEditorPane),
            MenuItem::action("Focus Preview", FocusPreviewPane),
            MenuItem::action("Split View", SplitPanes),
            MenuItem::action("Toggle Problems", ToggleProblems),
            MenuItem::action("Toggle Theme", ToggleTheme),
        ]),
        Menu::new("Help").items([
            MenuItem::action("Keyboard shortcuts", ShowShortcuts),
            MenuItem::action("About Apiary", ShowAbout),
        ]),
    ]);
}

impl Workspace {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        runtime: tokio::runtime::Handle,
        http_client: reqwest::Client,
        settings: AppSettings,
    ) -> Self {
        let window_controls_layout = system_window_controls_layout();
        let ui_language = settings.ui_language.clone();
        let url_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("https://… or grpc://host:port"));
        let body_input = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("json")
                .line_number(settings.show_line_numbers)
                .default_value("")
        });
        let credential_placeholder = ui_text(&ui_language, "Credential value (memory only)");
        let bearer_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(credential_placeholder);
            state.set_masked(true, window, cx);
            state
        });
        let api_key_name_placeholder = ui_text(&ui_language, "API-key name");
        let auth_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(api_key_name_placeholder));
        let endpoints_search_placeholder = ui_text(&ui_language, "Search endpoints");
        let operation_filter =
            cx.new(|cx| InputState::new(window, cx).placeholder(endpoints_search_placeholder));
        let schemas_search_placeholder = ui_text(&ui_language, "Search schemas");
        let schema_filter =
            cx.new(|cx| InputState::new(window, cx).placeholder(schemas_search_placeholder));
        let filter_placeholder = ui_text(&ui_language, "Filter endpoints…");
        let endpoint_list_filter =
            cx.new(|cx| InputState::new(window, cx).placeholder(filter_placeholder));
        let validation_limit_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(format!("{} MiB", settings.validation_limit_mb))
        });
        let seconds_suffix = ui_text(&ui_language, "seconds");
        let timeout_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(format!(
                "{} {seconds_suffix}",
                settings.request_timeout_seconds
            ))
        });
        let vim_timeout_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(format!("{} ms", settings.vim_timeout_ms))
        });
        let proto_include_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(ui_text(&ui_language, "Comma-separated include directories"))
                .default_value(
                    settings
                        .proto_include_paths
                        .iter()
                        .map(|path| path.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", "),
                )
        });
        let editor_font_size_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(format!("{} px", settings.editor_font_size))
        });
        let editor_line_spacing_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(format!("{}%", settings.editor_line_spacing_percent))
        });
        let ui_font_placeholder = if settings.ui_font_family.trim().is_empty() {
            ui_text(&ui_language, "Theme default")
        } else {
            settings.ui_font_family.clone()
        };
        let editor_font_placeholder = if settings.editor_font_family.trim().is_empty() {
            ui_text(&ui_language, "Theme default")
        } else {
            settings.editor_font_family.clone()
        };
        let ui_font_family_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(ui_font_placeholder));
        let editor_font_family_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(editor_font_placeholder));
        let settings_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(ui_text(&ui_language, "Search settings…"))
        });
        let settings_theme_filter = cx.new(|cx| {
            InputState::new(window, cx).placeholder(ui_text(&ui_language, "Filter themes…"))
        });
        let quick_jump_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(ui_text(
                &ui_language,
                "Jump to endpoint, schema, tab, or command…",
            ))
        });
        let problems_filter = cx.new(|cx| {
            InputState::new(window, cx).placeholder(ui_text(&ui_language, "Filter problems…"))
        });
        let settings_preview_editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("yaml")
                .line_number(settings.show_line_numbers)
                .soft_wrap(settings.word_wrap)
                .tab_size(TabSize {
                    tab_size: settings.indent_size as usize,
                    hard_tabs: false,
                })
                .folding(false)
                .default_value("openapi: 3.1.0\ninfo:\n  title: Pet Store\n  version: 1.0.0\n  description: A sample OpenAPI specification for previewing typography, wrapping, and syntax colors.\npaths:\n  /pets:\n    get:\n      summary: List pets")
        });
        // Keep the settings page reactive to its filter inputs, and let the
        // numeric fields save on Enter or when they lose focus.
        let mut settings_subscriptions = Vec::new();
        for input in [
            &settings_search_input,
            &settings_theme_filter,
            &problems_filter,
            &schema_filter,
        ] {
            settings_subscriptions.push(cx.subscribe(input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change | InputEvent::PressEnter { .. }) {
                    cx.notify();
                }
            }));
        }
        settings_subscriptions.push(cx.subscribe(
            &quick_jump_input,
            |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.quick_jump_selected = 0;
                    cx.notify();
                }
            },
        ));
        for input in [&validation_limit_input, &timeout_input] {
            settings_subscriptions.push(cx.subscribe_in(
                input,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        this.apply_limits(window, cx);
                    }
                },
            ));
        }
        settings_subscriptions.push(cx.subscribe_in(
            &vim_timeout_input,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.apply_vim_timeout(window, cx);
                }
            },
        ));
        settings_subscriptions.push(cx.subscribe_in(
            &proto_include_input,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.apply_proto_include_paths(window, cx);
                }
            },
        ));
        for input in [&editor_font_size_input, &editor_line_spacing_input] {
            settings_subscriptions.push(cx.subscribe_in(
                input,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        this.apply_editor_appearance(window, cx);
                    }
                },
            ));
        }
        for input in [&ui_font_family_input, &editor_font_family_input] {
            settings_subscriptions.push(cx.subscribe_in(
                input,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        this.apply_font_families(window, cx);
                    }
                },
            ));
        }
        let workspace_main_state = cx.new(|_| ResizableState::default());
        let workspace_main_observation = cx.observe(&workspace_main_state, |_, _, cx| cx.notify());
        let request_main_state = cx.new(|_| ResizableState::default());
        let request_main_observation = cx.observe(&request_main_state, |_, _, cx| cx.notify());
        let (watch_sender, mut watch_receiver) = tokio::sync::mpsc::unbounded_channel();
        let mut file_watcher = notify::RecommendedWatcher::new(
            move |result: notify::Result<notify::Event>| {
                if let Ok(event) = result
                    && matches!(
                        event.kind,
                        notify::EventKind::Create(_)
                            | notify::EventKind::Modify(_)
                            | notify::EventKind::Remove(_)
                    )
                {
                    for path in event.paths {
                        let _ = watch_sender.send(path);
                    }
                }
            },
            notify::Config::default(),
        )
        .ok();
        // Watch the home directory so edits to ~/.vimcorerc reach the Vim
        // engines without a restart (the toggle also reloads it).
        let mut watched_directories = HashSet::new();
        if let (Some(watcher), Some(home)) = (
            file_watcher.as_mut(),
            directories::UserDirs::new().map(|dirs| dirs.home_dir().to_path_buf()),
        ) && watcher
            .watch(&home, notify::RecursiveMode::NonRecursive)
            .is_ok()
        {
            watched_directories.insert(home);
        }
        let workspace_entity = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            while let Some(path) = watch_receiver.recv().await {
                let Some(entity) = workspace_entity.upgrade() else {
                    break;
                };
                entity.update(cx, |workspace, cx| {
                    workspace.mark_external_change(&path, cx);
                });
            }
        })
        .detach();

        let env_var_name_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(ui_text(&ui_language, "Variable name"))
        });
        let env_var_value_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(ui_text(&ui_language, "Variable value"))
        });
        let new_env_name_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(ui_text(&ui_language, "New environment…"))
        });
        let new_cookie_domain_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(ui_text(&ui_language, "Domain (e.g. api.example.com)"))
        });
        let new_cookie_name_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(ui_text(&ui_language, "Cookie name"))
        });
        let new_cookie_value_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(ui_text(&ui_language, "Cookie value"))
        });
        let response_headers_filter = cx.new(|cx| {
            InputState::new(window, cx).placeholder(ui_text(&ui_language, "Filter headers…"))
        });
        cx.observe(&response_headers_filter, |_, _, cx| cx.notify())
            .detach();
        let localhost_insecure_client =
            build_http_client(&settings, true).unwrap_or_else(|_| http_client.clone());
        let http_client = build_http_client(&settings, false).unwrap_or(http_client);
        let streaming_http_client =
            build_streaming_http_client(&settings, false).unwrap_or_else(|_| http_client.clone());
        let localhost_insecure_streaming_client = build_streaming_http_client(&settings, true)
            .unwrap_or_else(|_| localhost_insecure_client.clone());
        let initial_follow_cursor = settings.follow_cursor;
        let mut workspace = Self {
            documents: Vec::new(),
            active_document: 0,
            window_controls_layout,
            pending_window_close_discards: HashSet::new(),
            title_bar_drag_origin: None,
            next_document_id: 0,
            pending_documents: Vec::new(),
            pending_reflected_documents: Vec::new(),
            url_input,
            body_input,
            selected_content_type: String::new(),
            bearer_input,
            auth_mode: "none".to_string(),
            auth_name_input,
            operation_filter,
            schema_filter,
            endpoint_list_filter,
            expanded_used_by_schemas: HashSet::new(),
            preview_section: PreviewSection::default(),
            method_filter: String::new(),
            deprecated_only: false,
            diagnostics_open: false,
            request_validation_message: String::new(),
            focused_schema: None,
            preview_nav_history: Vec::new(),
            preview_scroll_handle: ScrollHandle::new(),
            endpoint_list_scroll_handle: UniformListScrollHandle::new(),
            pending_preview_scroll: None,
            pending_preview_scroll_passes: 0,
            follow_cursor: initial_follow_cursor,
            last_followed_line: None,
            expanded_api_description: false,
            document_auth_presets: HashMap::new(),
            quick_jump_open: false,
            quick_jump_input,
            quick_jump_selected: 0,
            quick_jump_scroll_handle: ScrollHandle::new(),
            problems_filter,
            problems_severity_filter: None,
            recent_files_exist_cache: HashMap::new(),
            settings_preview_editor,
            shortcuts_open: false,
            pane_layout: PaneLayout::Split,
            welcome_screen: false,
            validation_limit_input,
            timeout_input,
            proto_include_input,
            vim_timeout_input,
            editor_font_size_input,
            editor_zoom_scroll_accum: 0.0,
            editor_line_spacing_input,
            ui_font_family_input,
            editor_font_family_input,
            settings_search_input,
            settings_theme_filter,
            settings_theme_show_all: false,
            settings_theme_mode_filter: None,
            _settings_subscriptions: settings_subscriptions,
            settings_feedback: None,
            settings_tab_open: false,
            settings_tab_active: false,
            settings_section: SettingsSection::Appearance,
            runtime,
            http_client,
            localhost_insecure_client,
            streaming_http_client,
            localhost_insecure_streaming_client,
            env_var_name_input,
            env_var_value_input,
            new_env_name_input,
            cookie_jar: api::CookieJar::new(),
            new_cookie_domain_input,
            new_cookie_name_input,
            new_cookie_value_input,
            response_headers_filter,
            // The endpoint sidebar starts collapsed so the request builder and
            // response get the full width; the toggle in the top bar reveals it.
            request_sidebar_collapsed: true,
            settings,
            file_watcher,
            watched_directories,
            draft_save_generation: 0,
            status: "Ready".to_string(),
            request_result: String::new(),
            response_body_expanded: false,
            request_snippet: String::new(),
            request_history: load_request_history(),
            request_generation: 0,
            active_request: None,
            active_request_document: None,
            active_request_operation: None,
            request_result_document: None,
            request_result_operation: None,
            request_tabs: Vec::new(),
            active_request_tab: None,
            next_request_tab_id: 1,
            request_main_state,
            _request_main_observation: request_main_observation,
            selected_response_content_types: HashMap::new(),
            workspace_main_state,
            _workspace_main_observation: workspace_main_observation,
            focus_handle: cx.focus_handle(),
            connection_details_open: false,
            last_window_title: String::new(),
            windows_close_hook_installed: false,
            hovered_document_tab: None,
            hovered_operation: None,
            problems_drag_origin: None,
            preview_split_save_generation: 0,
            shortcuts_focus_handle: cx.focus_handle(),
            vim_globals: VimEngine::fresh_globals(),
            vim_bell_until: None,
            vim_timeout_generation: 0,
            vim_timeout_due: false,
            vim_message: None,
        };

        let restore_active_file = workspace.settings.active_file.clone();
        let drafts = load_drafts();
        for path in workspace.settings.open_files.clone() {
            if let Some(draft) = drafts
                .iter()
                .find(|draft| draft.path.as_ref() == Some(&path))
            {
                workspace.add_document(
                    draft.title.clone(),
                    Some(path.clone()),
                    draft.contents.clone(),
                    language_from_string(&draft.language),
                    window,
                    cx,
                );
                let restored_id = {
                    if let Some(document) = workspace
                        .documents
                        .iter_mut()
                        .find(|document| document.path.as_ref() == Some(&path))
                    {
                        document.dirty = draft.dirty;
                        *document.attached_schema.borrow_mut() = draft.attached_schema.clone();
                        document.attached_schema_source = draft.attached_schema_source.clone();
                        draft.attached_schema.is_some().then_some(document.id)
                    } else {
                        None
                    }
                };
                if let Some(document_id) = restored_id {
                    workspace.schedule_validation(document_id, false, cx);
                }
            } else if path.is_file() {
                workspace.open_path(&path, window, cx);
            }
        }
        for draft in drafts.iter().filter(|draft| draft.path.is_none()) {
            workspace.add_document(
                draft.title.clone(),
                None,
                draft.contents.clone(),
                language_from_string(&draft.language),
                window,
                cx,
            );
            let restored_id = {
                if let Some(document) = workspace.documents.last_mut() {
                    document.dirty = draft.dirty;
                    *document.attached_schema.borrow_mut() = draft.attached_schema.clone();
                    document.attached_schema_source = draft.attached_schema_source.clone();
                    draft.attached_schema.is_some().then_some(document.id)
                } else {
                    None
                }
            };
            if let Some(document_id) = restored_id {
                workspace.schedule_validation(document_id, false, cx);
            }
        }
        if workspace.documents.is_empty() {
            workspace.add_document(
                "Untitled API".to_string(),
                None,
                STARTER_DOCUMENT.to_string(),
                "yaml",
                window,
                cx,
            );
            workspace.welcome_screen = true;
        }
        if let Some(active_file) = restore_active_file.as_ref()
            && let Some(index) = workspace
                .documents
                .iter()
                .position(|document| document.path.as_ref() == Some(active_file))
        {
            workspace.active_document = index;
        }

        workspace
    }

    fn on_new(&mut self, _: &NewDocument, window: &mut Window, cx: &mut Context<Self>) {
        self.new_document(window, cx);
    }

    fn on_open(&mut self, _: &OpenDocument, window: &mut Window, cx: &mut Context<Self>) {
        self.open_file_dialog(window, cx);
    }

    fn on_open_url(&mut self, _: &OpenUrl, window: &mut Window, cx: &mut Context<Self>) {
        self.open_url_dialog(window, cx);
    }

    fn on_import_curl(&mut self, _: &ImportCurl, window: &mut Window, cx: &mut Context<Self>) {
        self.open_import_curl_dialog(window, cx);
    }

    pub(super) fn document_tab_is_active(&self) -> bool {
        !self.welcome_screen && !self.settings_tab_active && self.active_request_tab.is_none()
    }

    fn open_settings_section(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        self.settings_tab_open = true;
        self.settings_tab_active = true;
        self.settings_section = section;
        cx.notify();
    }

    fn schedule_preview_width_save(&mut self, cx: &mut Context<Self>) {
        self.preview_split_save_generation = self.preview_split_save_generation.wrapping_add(1);
        let generation = self.preview_split_save_generation;
        cx.spawn(async move |workspace, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let _ = workspace.update(cx, |this, _| {
                if this.preview_split_save_generation == generation {
                    save_settings(&this.settings);
                }
            });
        })
        .detach();
    }

    pub(crate) fn reset_split_layout(&mut self, cx: &mut Context<Self>) {
        let defaults = AppSettings::default();
        self.settings.preview_width = defaults.preview_width;
        self.settings.problems_panel_height = defaults.problems_panel_height;
        self.workspace_main_state = cx.new(|_| ResizableState::default());
        self._workspace_main_observation =
            cx.observe(&self.workspace_main_state, |_, _, cx| cx.notify());
        self.request_main_state = cx.new(|_| ResizableState::default());
        self._request_main_observation =
            cx.observe(&self.request_main_state, |_, _, cx| cx.notify());
        self.request_sidebar_collapsed = true;
        self.pane_layout = PaneLayout::Split;
        save_settings(&self.settings);
        self.status = ui_text(&self.settings.ui_language, "Split pane layout reset");
        cx.notify();
    }

    fn on_save(&mut self, _: &SaveDocument, window: &mut Window, cx: &mut Context<Self>) {
        if !self.document_tab_is_active() {
            return;
        }
        self.save_active(window, cx);
    }

    fn on_save_as(&mut self, _: &SaveDocumentAs, window: &mut Window, cx: &mut Context<Self>) {
        if !self.document_tab_is_active() {
            return;
        }
        self.save_as(window, cx);
    }

    fn on_export_json(&mut self, _: &ExportJson, _: &mut Window, cx: &mut Context<Self>) {
        if !self.document_tab_is_active() {
            return;
        }
        self.export("json", cx);
    }

    fn on_export_yaml(&mut self, _: &ExportYaml, _: &mut Window, cx: &mut Context<Self>) {
        if !self.document_tab_is_active() {
            return;
        }
        self.export("yaml", cx);
    }

    fn on_convert_json(&mut self, _: &ConvertToJson, window: &mut Window, cx: &mut Context<Self>) {
        if !self.document_tab_is_active() {
            return;
        }
        self.convert_active("json", window, cx);
    }

    fn on_convert_yaml(&mut self, _: &ConvertToYaml, window: &mut Window, cx: &mut Context<Self>) {
        if !self.document_tab_is_active() {
            return;
        }
        self.convert_active("yaml", window, cx);
    }

    fn on_close(&mut self, _: &CloseDocument, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_tab_active {
            self.settings_tab_open = false;
            self.settings_tab_active = false;
            cx.notify();
            return;
        }
        if let Some(tab_id) = self.active_request_tab {
            self.close_request_tab(tab_id, cx);
            return;
        }
        if !self.welcome_screen {
            self.close_active(window, cx);
        }
    }

    fn on_format(&mut self, _: &FormatDocument, window: &mut Window, cx: &mut Context<Self>) {
        if !self.document_tab_is_active() {
            return;
        }
        self.format_active(window, cx);
    }

    fn on_validate_document(
        &mut self,
        _: &ValidateDocument,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.document_tab_is_active() {
            return;
        }
        self.validate_active(false, cx);
    }

    fn on_search_document(
        &mut self,
        _: &SearchDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings_tab_active {
            self.settings_search_input.update(cx, |state, cx| {
                state.focus(window, cx);
            });
            return;
        }
        if let Some(tab_id) = self.active_request_tab {
            if let Some(tab) = self.request_tabs.iter().find(|tab| tab.id == tab_id) {
                if !tab.request_result.trim().is_empty() {
                    let response_input = tab.response_input.clone();
                    response_input.update(cx, |state, cx| {
                        state.open_search(false, cx);
                    });
                } else {
                    self.endpoint_list_filter.update(cx, |state, cx| {
                        state.focus(window, cx);
                    });
                }
            }
            return;
        }
        if !self.welcome_screen
            && let Some(editor) = self.active().map(|document| document.editor.clone())
        {
            editor.update(cx, |state, cx| {
                state.open_search(false, cx);
            });
        }
    }

    fn on_find_replace(&mut self, _: &FindReplace, _: &mut Window, cx: &mut Context<Self>) {
        if !self.document_tab_is_active() {
            return;
        }
        if let Some(editor) = self.active().map(|document| document.editor.clone()) {
            editor.update(cx, |state, cx| {
                state.open_search(true, cx);
            });
        }
    }

    fn on_send_active_request(
        &mut self,
        _: &SendActiveRequest,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings_tab_active {
            return;
        }
        if let Some(tab_id) = self.active_request_tab {
            self.send_request_tab(tab_id, cx);
        }
    }

    fn cycle_tab(&mut self, forward: bool, cx: &mut Context<Self>) {
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum TabRef {
            Doc(usize),
            Req(u64),
            Settings,
        }
        let mut order: Vec<TabRef> = (0..self.documents.len()).map(TabRef::Doc).collect();
        order.extend(self.request_tabs.iter().map(|tab| TabRef::Req(tab.id)));
        if self.settings_tab_open {
            order.push(TabRef::Settings);
        }
        if order.len() <= 1 {
            return;
        }
        let current = if self.settings_tab_active {
            TabRef::Settings
        } else if let Some(tab_id) = self.active_request_tab {
            TabRef::Req(tab_id)
        } else {
            TabRef::Doc(self.active_document)
        };
        let pos = order
            .iter()
            .position(|entry| *entry == current)
            .unwrap_or(0);
        let next = if forward {
            (pos + 1) % order.len()
        } else if pos == 0 {
            order.len() - 1
        } else {
            pos - 1
        };
        match order[next] {
            TabRef::Doc(idx) => {
                self.active_document = idx;
                self.active_request_tab = None;
                self.settings_tab_active = false;
                self.persist_workspace();
            }
            TabRef::Req(tab_id) => {
                self.activate_request_tab(tab_id, cx);
                return;
            }
            TabRef::Settings => {
                self.settings_tab_active = true;
            }
        }
        cx.notify();
    }

    fn on_next_tab(&mut self, _: &NextTab, _: &mut Window, cx: &mut Context<Self>) {
        self.cycle_tab(true, cx);
    }

    fn on_prev_tab(&mut self, _: &PrevTab, _: &mut Window, cx: &mut Context<Self>) {
        self.cycle_tab(false, cx);
    }

    fn on_validate_remote_refs(
        &mut self,
        _: &ValidateRemoteRefs,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.document_tab_is_active() {
            return;
        }
        self.validate_active(true, cx);
    }

    fn on_open_quick_jump(
        &mut self,
        _: &OpenQuickJump,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shortcuts_open = false;
        self.quick_jump_open = !self.quick_jump_open;
        if self.quick_jump_open {
            self.quick_jump_selected = 0;
            self.quick_jump_input.update(cx, |state, cx| {
                state.set_value(String::new(), window, cx);
                state.focus(window, cx);
            });
        }
        cx.notify();
    }

    fn on_dismiss_overlay(
        &mut self,
        _: &DismissOverlay,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let overlay_open = self.shortcuts_open || self.quick_jump_open;
        if overlay_open {
            self.shortcuts_open = false;
            self.quick_jump_open = false;
            cx.notify();
            return;
        }
        if !self.settings_tab_active
            && let Some(tab_id) = self.active_request_tab
            && self
                .request_tabs
                .iter()
                .any(|tab| tab.id == tab_id && tab.active_request.is_some())
        {
            self.cancel_request_tab(tab_id, cx);
            return;
        }
        if should_send_escape_to_vim(self.settings.vim_mode, overlay_open)
            && self.document_tab_is_active()
        {
            self.on_vim_escape(window, cx);
        }
    }

    fn on_show_shortcuts(
        &mut self,
        _: &ShowShortcuts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.quick_jump_open = false;
        self.shortcuts_open = true;
        self.shortcuts_focus_handle.focus(window, cx);
        cx.notify();
    }

    fn on_focus_editor_pane(
        &mut self,
        _: &FocusEditorPane,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pane_layout = PaneLayout::Editor;
        self.status = "Editor focus enabled".to_string();
        cx.notify();
    }

    fn on_focus_preview_pane(
        &mut self,
        _: &FocusPreviewPane,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pane_layout = PaneLayout::Preview;
        self.status = "Preview focus enabled".to_string();
        cx.notify();
    }

    fn on_split_panes(&mut self, _: &SplitPanes, _: &mut Window, cx: &mut Context<Self>) {
        self.pane_layout = PaneLayout::Split;
        self.settings.show_preview = true;
        save_settings(&self.settings);
        self.status = "Split view enabled".to_string();
        cx.notify();
    }

    fn on_toggle_preview(
        &mut self,
        _: &TogglePreview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let narrow_window = window.bounds().size.width.as_f32() < breakpoint::NARROW;
        let (pane_layout, show_preview) = toggle_preview_layout(
            self.pane_layout,
            self.settings.show_preview,
            self.welcome_screen,
            narrow_window,
        );
        self.pane_layout = pane_layout;
        self.settings.show_preview = show_preview;
        if !narrow_window {
            save_settings(&self.settings);
        }
        let preview_visible = is_preview_visible(
            self.pane_layout,
            self.settings.show_preview,
            self.welcome_screen,
            narrow_window,
        );
        self.status = if preview_visible {
            "Preview shown"
        } else {
            "Preview hidden"
        }
        .to_string();
        cx.notify();
    }

    fn on_toggle_problems(&mut self, _: &ToggleProblems, _: &mut Window, cx: &mut Context<Self>) {
        self.diagnostics_open = !self.diagnostics_open;
        cx.notify();
    }

    fn on_load_sample(&mut self, _: &LoadSample, window: &mut Window, cx: &mut Context<Self>) {
        self.add_document(
            "Pet Store sample".to_string(),
            None,
            SAMPLE_DOCUMENT.to_string(),
            "yaml",
            window,
            cx,
        );
        self.status = "Loaded the Pet Store sample in a new document".to_string();
        cx.notify();
    }

    fn on_about(&mut self, _: &ShowAbout, window: &mut Window, cx: &mut Context<Self>) {
        let ui_language = self.settings.ui_language.clone();
        window.open_dialog(cx, move |dialog, _, cx| {
            let theme = cx.theme();
            dialog
                .title(ui_text(&ui_language, "About Apiary"))
                .w(px(420.))
                .centered()
                .child(
                    v_flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .py_3()
                        .child(
                            div()
                                .size(px(welcome_layout::LOGO_SIZE))
                                .rounded(px(18.))
                                .overflow_hidden()
                                .child(
                                    img(app_logo_image())
                                        .size_full()
                                        .object_fit(ObjectFit::Contain),
                                ),
                        )
                        .child(
                            div()
                                .text_xl()
                                .font_weight(FontWeight::BOLD)
                                .child("Apiary"),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .child(format!(
                                    "{} {}",
                                    ui_text(&ui_language, "Version"),
                                    env!("CARGO_PKG_VERSION")
                                )),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_center()
                                .child(ui_text(
                                    &ui_language,
                                    "A native OpenAPI editor, validator, documentation explorer, and HTTP client.",
                                )),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(ui_text(
                                    &ui_language,
                                    "Built with GPUI Kit. No browser runtime required.",
                                )),
                        ),
                )
                .footer(
                    DialogFooter::new().child(DialogClose::new().trigger(|button| {
                        button.label(ui_text(&ui_language, "Close"))
                    })),
                )
        });
        self.status = "Apiary — native OpenAPI editor, built with GPUI Kit".to_string();
        cx.notify();
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.vim_timeout_due {
            self.vim_timeout_due = false;
            self.handle_vim_timeout(window, cx);
        }
        for (title, path, contents, language) in std::mem::take(&mut self.pending_documents) {
            self.add_document(title, path, contents, language, window, cx);
        }
        for (title, model) in std::mem::take(&mut self.pending_reflected_documents) {
            self.add_reflected_document(title, model, window, cx);
        }
        if self.follow_cursor
            && !self.welcome_screen
            && self.active_request_tab.is_none()
            && !self.settings_tab_active
        {
            let cursor_info = self.active().map(|document| {
                let line = document.editor.read(cx).cursor_position().line;
                (document.id, line)
            });
            if let Some((doc_id, line)) = cursor_info
                && self.last_followed_line != Some((doc_id, line))
            {
                self.last_followed_line = Some((doc_id, line));
                self.sync_preview_to_cursor_line(doc_id, line as usize, cx);
            }
        }

        let document = &self.documents[self.active_document];
        let title = document.title.clone();
        let dirty = document.dirty;
        let document_id = document.id;
        let external_change = document.external_change;
        let is_swagger2 = document.is_swagger2;
        let show_document_workspace =
            self.active_request_tab.is_none() && !self.settings_tab_active;
        let show_diagnostics_panel = self.diagnostics_open && show_document_workspace;
        let spec_diagnostics = if show_diagnostics_panel {
            document.spec_diagnostics.clone()
        } else {
            Vec::new()
        };
        let window_title = format!("{title}{}", if dirty { " •" } else { "" });
        if self.last_window_title != window_title {
            window.set_window_title(&window_title);
            self.last_window_title = window_title;
        }
        let tab_border = cx.theme().border;
        let narrow_window = window.bounds().size.width.as_f32() < breakpoint::NARROW;
        let preview_visible = is_preview_visible(
            self.pane_layout,
            self.settings.show_preview,
            self.welcome_screen,
            narrow_window,
        );
        let ui_language = self.settings.ui_language.clone();
        let window_corners = window_corner_radii(window, cx);
        let tab_bar = self.render_title_bar(window, cx);
        let preview = if preview_visible && show_document_workspace {
            self.render_preview_pane(document_id, cx)
        } else {
            div().into_any_element()
        };

        let workspace = cx.entity();
        let diagnostics_panel = if show_diagnostics_panel {
            Some(self.render_problems_panel(&spec_diagnostics, cx))
        } else {
            None
        };

        let editor_visible = self.pane_layout != PaneLayout::Preview;

        let shortcuts_overlay = if self.shortcuts_open {
            Some(self.render_shortcuts_overlay(cx))
        } else {
            None
        };
        let quick_jump_overlay = if self.quick_jump_open {
            Some(self.render_quick_jump_overlay(cx))
        } else {
            None
        };

        let pane_switcher = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap_2()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(tab_border)
            .bg(cx.theme().tab_bar)
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(ui_text(&ui_language, "View")),
            )
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        Button::new("narrow-editor-pane")
                            .label(ui_text(&ui_language, "Editor"))
                            .ghost()
                            .selected(self.pane_layout != PaneLayout::Preview)
                            .aria_selected(self.pane_layout != PaneLayout::Preview)
                            .accessibility_label(ui_text(&ui_language, "Show editor pane"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.on_focus_editor_pane(&FocusEditorPane, window, cx);
                            })),
                    )
                    .child(
                        Button::new("narrow-preview-pane")
                            .label(ui_text(&ui_language, "Preview"))
                            .ghost()
                            .selected(self.pane_layout == PaneLayout::Preview)
                            .aria_selected(self.pane_layout == PaneLayout::Preview)
                            .accessibility_label(ui_text(&ui_language, "Show preview pane"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.on_focus_preview_pane(&FocusPreviewPane, window, cx);
                            })),
                    ),
            );
        let additional_window_border = match window.window_decorations() {
            Decorations::Client { tiling } => {
                (!tiling.top, !tiling.right, !tiling.bottom, !tiling.left)
            }
            Decorations::Server => (false, false, false, false),
        };
        let settings_tab_content = if self.settings_tab_active {
            Some(self.render_settings_tab(narrow_window, cx))
        } else {
            None
        };
        let request_tab_content = if self.active_request_tab.is_some() && !self.settings_tab_active
        {
            Some(self.render_request_tab(window, cx))
        } else {
            None
        };
        let root = v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .border_color(cx.theme().window_border)
            .when(additional_window_border.0, |this| this.border_t_1())
            .when(additional_window_border.1, |this| this.border_r_1())
            .when(additional_window_border.2, |this| this.border_b_1())
            .when(additional_window_border.3, |this| this.border_l_1())
            .rounded_tl(window_corners.top_left)
            .rounded_tr(window_corners.top_right)
            .rounded_bl(window_corners.bottom_left)
            .rounded_br(window_corners.bottom_right)
            .overflow_hidden()
            .key_context(WORKSPACE_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_new))
            .on_action(cx.listener(Self::on_open))
            .on_action(cx.listener(Self::on_open_url))
            .on_action(cx.listener(Self::on_import_curl))
            .on_action(cx.listener(Self::on_save))
            .on_action(cx.listener(Self::on_save_as))
            .on_action(cx.listener(Self::on_export_json))
            .on_action(cx.listener(Self::on_export_yaml))
            .on_action(cx.listener(Self::on_convert_json))
            .on_action(cx.listener(Self::on_convert_yaml))
            .on_action(cx.listener(Self::on_convert_swagger2))
            .on_action(cx.listener(Self::on_bundle_external_refs))
            .on_action(cx.listener(Self::on_close))
            .on_action(cx.listener(Self::on_format))
            .on_action(cx.listener(Self::on_validate_document))
            .on_action(cx.listener(Self::on_validate_remote_refs))
            .on_action(cx.listener(Self::on_search_document))
            .on_action(cx.listener(Self::on_find_replace))
            .on_action(cx.listener(Self::on_send_active_request))
            .on_action(cx.listener(Self::on_next_tab))
            .on_action(cx.listener(Self::on_prev_tab))
            .on_action(cx.listener(Self::on_toggle_preview))
            .on_action(cx.listener(Self::on_toggle_problems))
            .on_action(cx.listener(Self::on_load_sample))
            .on_action(cx.listener(Self::on_toggle_theme))
            .on_action(cx.listener(Self::on_show_settings))
            .on_action(cx.listener(Self::on_about))
            .on_action(cx.listener(Self::on_open_quick_jump))
            .on_action(cx.listener(Self::on_dismiss_overlay))
            .on_action(cx.listener(Self::on_show_shortcuts))
            .on_action(cx.listener(Self::on_focus_editor_pane))
            .on_action(cx.listener(Self::on_focus_preview_pane))
            .on_action(cx.listener(Self::on_split_panes))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                for path in paths.paths() {
                    this.open_path(path, window, cx);
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if let Some(origin) = this.title_bar_drag_origin {
                    if event.pressed_button != Some(MouseButton::Left) {
                        this.title_bar_drag_origin = None;
                    } else if (event.position.x - origin.x).abs() > px(chrome::DRAG_THRESHOLD)
                        || (event.position.y - origin.y).abs() > px(chrome::DRAG_THRESHOLD)
                    {
                        this.title_bar_drag_origin = None;
                        window.start_window_move();
                    }
                }
                if let Some((origin, start_height)) = this.problems_drag_origin {
                    let delta = (origin.y - event.position.y).as_f32();
                    let next = (start_height + delta).clamp(110., 480.);
                    if (this.settings.problems_panel_height - next).abs() >= 1. {
                        this.settings.problems_panel_height = next;
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.title_bar_drag_origin = None;
                    if this.problems_drag_origin.take().is_some() {
                        save_settings(&this.settings);
                    }
                }),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .child(tab_bar)
                    .when(
                        external_change
                            && !self.welcome_screen
                            && self.active_request_tab.is_none()
                            && !self.settings_tab_active,
                        |this| {
                            this.child(
                                h_flex()
                                    .w_full()
                                    .min_h(px(42.))
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .px_3()
                                    .py_1()
                                    .border_b_1()
                                    .border_color(cx.theme().yellow.opacity(0.4))
                                    .bg(cx.theme().yellow.opacity(0.12))
                                    .child(
                                        h_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                Icon::new(assets::IconName::TriangleAlert)
                                                    .flex_none()
                                                    .small()
                                                    .text_color(cx.theme().yellow),
                                            )
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .child(ui_text(&ui_language, "This file changed on disk. Reloading will discard local edits.")),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .child(
                                                Button::new("confirm-reload-external-file")
                                                    .label(ui_text(&ui_language, "Reload from Disk"))
                                                    .primary()
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        this.reload_external_change(document_id, window, cx)
                                                    })),
                                            )
                                            .child(
                                                Button::new("keep-external-file-edits")
                                                    .label(ui_text(&ui_language, "Keep Editing"))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        let title = this
                                                            .documents
                                                            .iter_mut()
                                                            .find(|document| document.id == document_id)
                                                            .map(|document| {
                                                                document.external_change = false;
                                                                document.title.clone()
                                                            });
                                                        if let Some(title) = title {
                                                            this.status = ui_text_with(
                                                                &this.settings.ui_language,
                                                                "Keeping local contents for {title}",
                                                                &[("{title}", &title)],
                                                            );
                                                        }
                                                        cx.notify();
                                                    })),
                                            ),
                                    ),
                            )
                        },
                    )
                    .when(
                        is_swagger2
                            && !self.welcome_screen
                            && self.active_request_tab.is_none()
                            && !self.settings_tab_active,
                        |this| {
                            this.child(
                                h_flex()
                                    .w_full()
                                    .min_h(px(42.))
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .px_3()
                                    .py_1()
                                    .border_b_1()
                                    .border_color(cx.theme().blue.opacity(0.4))
                                    .bg(cx.theme().blue.opacity(0.10))
                                    .child(
                                        h_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                Icon::new(assets::IconName::Info)
                                                    .flex_none()
                                                    .small()
                                                    .text_color(cx.theme().blue),
                                            )
                                            .child(
                                                div().text_sm().child(ui_text(
                                                    &ui_language,
                                                    "Swagger 2.0 specification detected. Convert it to OpenAPI 3.0 to explore and test endpoints.",
                                                )),
                                            ),
                                    )
                                    .child(
                                        Button::new("banner-convert-swagger2")
                                            .label(ui_text(
                                                &ui_language,
                                                "Convert to OpenAPI 3.0",
                                            ))
                                            .primary()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.on_convert_swagger2(
                                                    &ConvertSwagger2,
                                                    window,
                                                    cx,
                                                );
                                            })),
                                    ),
                            )
                        },
                    )
                    .when(
                        narrow_window
                            && !self.welcome_screen
                            && self.active_request_tab.is_none()
                            && !self.settings_tab_active,
                        |this| this.child(pane_switcher),
                    )
                    .when_some(settings_tab_content, |this, content| {
                        this.child(div().flex_1().min_h_0().child(content))
                    })
                    .when_some(request_tab_content, |this, content| {
                        this.child(div().flex_1().min_h_0().child(content))
                    })
                    .when(
                        self.active_request_tab.is_none() && !self.settings_tab_active,
                        |this| {
                        this.child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(
                                h_resizable("workspace-main")
                                    .with_state(&self.workspace_main_state)
                                    .on_resize(move |state, _, cx| {
                                        let sizes = state.read(cx).sizes();
                                        if let Some(width) = sizes
                                            .get(1)
                                            .map(|size| size.as_f32().clamp(360., 700.))
                                        {
                                            workspace.update(cx, |this, cx| {
                                                if (this.settings.preview_width - width).abs() >= 1. {
                                                    this.settings.preview_width = width;
                                                    this.schedule_preview_width_save(cx);
                                                }
                                            });
                                        }
                                    })
                                    .child(
                                        resizable_panel()
                                            .visible(editor_visible)
                                            .child(
                                                div()
                                                    .relative()
                                                    .size_full()
                                                    .child(self.render_editor_content(window, cx))
                                            ),
                                    )
                                    .child(
                                        resizable_panel()
                                            .size(px(if self.pane_layout == PaneLayout::Preview {
                                                window.bounds().size.width.as_f32()
                                            } else {
                                                self.settings.preview_width
                                            }))
                                            .size_range(
                                                px(360.)
                                                    ..px(if self.pane_layout == PaneLayout::Preview {
                                                        window.bounds().size.width.as_f32()
                                                    } else {
                                                        700.
                                                    }),
                                            )
                                            .visible(preview_visible)
                                            .child(
                                                div()
                                                    .relative()
                                                    .size_full()
                                                    .child(preview),
                                            ),
                                    ),
                            ),
                    )
                    })
                    .when_some(diagnostics_panel, |this, panel| this.child(panel)),
            )
            .when_some(self.render_vim_command_line(cx), |this, line| {
                this.child(line)
            })
            .child(self.render_status_bar(window, cx));

        root.when_some(shortcuts_overlay, |this, overlay| {
            this.child(
                div()
                    .id("shortcuts-backdrop")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .items_start()
                    .pt(px(54.))
                    .bg(rgba(0x00000066))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.shortcuts_open = false;
                            cx.notify();
                        }),
                    )
                    .child(overlay),
            )
        })
        .when_some(quick_jump_overlay, |this, overlay| {
            this.child(
                div()
                    .id("quick-jump-backdrop")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .items_start()
                    .pt(px(54.))
                    .bg(rgba(0x00000066))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.quick_jump_open = false;
                            cx.notify();
                        }),
                    )
                    .child(overlay),
            )
        })
    }
}

pub(crate) use self::settings::{AppSettings, load_settings};
use self::settings::{
    build_http_client, build_streaming_http_client, save_settings, settings_path,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum StartupTarget {
    File(PathBuf),
    Url(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CliAction {
    Help,
    Version,
    Run(Vec<StartupTarget>),
}

/// Parses command-line arguments into file paths, remote URLs, or `--help`/`--version`.
pub(crate) fn parse_startup_args<I, S>(args: I) -> CliAction
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut targets = Vec::new();
    let mut positional_only = false;
    for raw in args {
        let arg = raw.as_ref();
        if arg.is_empty() {
            continue;
        }
        if !positional_only {
            match arg {
                "-h" | "--help" => return CliAction::Help,
                "-V" | "--version" => return CliAction::Version,
                "--" => {
                    positional_only = true;
                    continue;
                }
                _ if arg.starts_with("-psn_") => continue,
                _ if arg.starts_with('-') => continue,
                _ => {}
            }
        }
        if arg.starts_with("http://") || arg.starts_with("https://") {
            targets.push(StartupTarget::Url(arg.to_string()));
        } else if arg.starts_with("file://") {
            if let Ok(parsed) = url::Url::parse(arg)
                && let Ok(path) = parsed.to_file_path()
            {
                targets.push(StartupTarget::File(path));
            }
        } else {
            targets.push(StartupTarget::File(PathBuf::from(arg)));
        }
    }
    CliAction::Run(targets)
}

impl Workspace {
    /// Opens files or remote OpenAPI URLs passed via command-line arguments or
    /// OS file associations on startup.
    pub(crate) fn open_startup_targets(
        &mut self,
        targets: Vec<StartupTarget>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for target in targets {
            match target {
                StartupTarget::File(path) => {
                    self.open_path(&path, window, cx);
                }
                StartupTarget::Url(url) => {
                    self.welcome_screen = false;
                    self.open_url_string(url, cx);
                }
            }
        }
    }
}
use self::vim_engine::{SharedGlobals, VimEngine, VimOptions};
use self::vim_keys::{VimBlockInsert, VimMessage, VimUndoState};

#[cfg(test)]
use gpui_kit::component::theme::ThemeMode;
mod documents;
mod requests;
mod settings;
#[cfg(test)]
mod tests;
mod views;
mod vim_engine;
mod vim_keys;
