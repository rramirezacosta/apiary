# GraphQL support plan

## Goal

Open/edit GraphQL documents (`.graphql`/`.gql`: schema SDL, executable operations, or
introspection JSON), browse the schema in the preview, and run queries and mutations
(subscriptions later) against an endpoint, with schema-aware diagnostics, completion and hover.

## Where things live today (the seams this feature plugs into)

| Concern | Current code |
|---|---|
| Document state (`Document`, `RequestTab`) | `src/app/mod.rs` (structs at L438/L588), per-format model field `proto_model` at L456 |
| Validation pipeline (`schedule_validation` → `apply_*_analysis`) | `src/app/documents.rs` (`schedule_validation` L343, `apply_analysis` L432, `apply_proto_analysis` L559) |
| Preview model (`Operation`, `ApiInfo`) | `src/api/model.rs`, rendered by `src/app/views/preview/` |
| HTTP request build/send | `src/api/request.rs`, `Workspace::send_request_tab` in `src/app/requests.rs` (L956) |
| Editor language + completions | `src/formats.rs`, `src/openapi_lsp.rs`, `src/proto_lsp.rs` |
| Method badge colors | `ui::method_color` in `src/ui/mod.rs` (L268) |
| Settings | `src/app/settings.rs` (e.g. `proto_include_paths` L132) |
| i18n | `locales/*.json` via `ui_text()` |

Relevant facts: documents are plain text plus a `language` string, and per-format analysis
hangs off the `Document` (the proto work is the template). gpui-kit already ships a
**`tree-sitter-graphql`** feature (only yaml, proto and json are enabled in `Cargo.toml` today).
There are no GraphQL crates in the dependency tree.

## Design decisions

1. **Third document format, not a special case**: add `"graphql"` to the language plumbing,
   but replace the `is_proto` boolean branch in `schedule_validation` with a small
   `DocumentFormat { OpenApi, Proto, Graphql }` helper so three formats don't become nested ifs.
2. **Syntax engine**: `apollo-parser` (rowan CST with error recovery and byte spans for both SDL
   and executable documents) for parsing, plus our own `GraphqlModel` for semantics (types,
   fields, arguments, directives, root operation types, descriptions). Introspection JSON is
   normalized with serde. `graphql-parser` is the fallback if apollo version churn hurts.
3. **One document can be schema, operations, or both**: the model records `has_schema` and
   `has_operations`; the preview shows the schema when there is one and falls back to listing
   the parsed operations otherwise. Operations validate against the document schema first, then
   an attached endpoint schema.
4. **Reuse the preview, don't fork it**: map root fields to `Operation` (`method` =
   `query`/`mutation`/`subscription`, `path` = `Type.field`, `tag` = root type name), arguments
   to `Parameter` (location `argument`), and named types to synthetic JSON-Schema entries in
   `ApiInfo.schemas` so `preview/schemas.rs` renders them. Add GraphQL colors to
   `ui::method_color` (unknown methods currently render muted).
5. **Schema sources are unified**: SDL in the buffer, introspection JSON pasted/opened, or live
   endpoint introspection (standard introspection query over the existing reqwest client).
   Remote schemas become a virtual read-only SDL document, so preview, LSP and request tabs all
   consume one code path, with an explicit precedence (document SDL > attached endpoint schema).
6. **The request tab is endpoint-centric**: GraphQL has no paths, so a tab is (endpoint URL,
   query, variables, operation name, headers/auth). Add a `RequestProtocol { Http, Graphql }`
   discriminator to `RequestTab` and build `{"query","variables","operationName"}` at send
   time; the existing POST pipeline keeps cookies, auth, history, timing, SSE and JSON-tree
   response rendering working.
7. **Editor intelligence in `src/graphql_lsp.rs`**, mirroring `proto_lsp.rs`, instead of growing
   `openapi_lsp.rs`.

## Phases

### Phase 0 — Dependencies & spikes (1–2 days)

- Enable gpui-kit `tree-sitter-graphql`; add `apollo-parser`.
- Spike A: parse SDL + operations with error recovery; map errors to
  `Diagnostic { severity, range }`.
- Spike B: introspection JSON → model → synthetic JSON Schema that `preview/schemas.rs` renders.
- Spike C: POST a query with variables through the existing reqwest client to a public endpoint.
- **Exit:** versions pinned in `Cargo.lock`, `.graphql` highlighting renders in the editor.

### Phase 1 — GraphQL documents: editing

- `src/formats.rs`: `.graphql`, `.gql`, `.graphqls → "graphql"` in
  `language_for_path`/`language_from_string_checked`; skip YAML/JSON convert and format paths.
- New `src/graphql/` module:
  - `parse.rs` — apollo-parser driven diagnostics with source ranges.
  - `model.rs` — schema types, root operation types, fields, arguments, directives; parsed
    operations with their selections and variable definitions.
  - `introspection.rs` — normalize `data.__schema` / bare `__schema` payloads into the model.
  - `preview.rs` — model → `ApiInfo`/`Operation` mapping.
- `src/app/mod.rs`/`documents.rs`: `graphql_model` field on `Document`; branch in
  `schedule_validation`; `apply_graphql_analysis` mirroring `apply_proto_analysis`; clear the
  model when the size limit skips validation.
- New `src/graphql_lsp.rs`: keyword/type/field completion, hover (type and description),
  diagnostics; wire it in `add_document` where proto providers are selected today.
- `src/main.rs`: register modules; locales: new strings.
- **Exit:** `.graphql` opens with highlighting, live diagnostics, completions, hover, and save.

### Phase 2 — Preview browsing

- `src/graphql/preview.rs`: root fields → operations grouped by Query/Mutation/Subscription;
  types → schemas; carry deprecations, descriptions and argument types.
- `src/app/views/preview/`: operation card shows arguments and return type; schema list renders
  object/interface/union/enum/input/scalar types.
- `src/app/views/welcome.rs`: "Open .graphql" affordance.
- **Exit:** browsing a schema shows types and root fields; snapshot tests pass.

### Phase 3 — Schema sources & introspection

- Detect introspection JSON in the buffer and normalize it to SDL/model.
- "Attach schema from endpoint" flow: fetch introspection with the existing client, store the
  result as a virtual read-only SDL document linked to the operations document.
- Explicit precedence and clear error states (auth required, introspection disabled, TLS or
  network failure).
- **Exit:** paste introspection JSON or connect to an endpoint → preview shows the schema.

### Phase 4 — Request tab (queries & mutations)

- `RequestTab`: `protocol: RequestProtocol { Http, Graphql }`; seed query text, variables JSON,
  operation name and endpoint.
- `src/app/requests.rs`: `build_request_tab` seeds the GraphQL fields; `send_request_tab` builds
  the JSON envelope and reuses the HTTP sender.
- `request_tab/left_pane.rs`: query editor, variables editor, endpoint; hide HTTP-only controls
  (path params, form rows).
- `request_tab/response_pane.rs`: reuse JSON tree; split `data` and `errors`; headers and timing.
- History entries + replay; `src/api/snippets.rs`: curl snippet with the JSON envelope.
- **Exit:** end-to-end query and mutation from the UI against a test server.

### Phase 5 — Schema-aware authoring

- Validate operations against the effective schema: unknown fields, argument types, required
  arguments, variable types, selection-set rules; map to diagnostics.
- Completion from the schema at the cursor (fields of the current type, enum values), hover
  with field signatures, go-to-definition from field to type.
- **Exit:** editing an operation against a schema flags mistakes and completes fields.

### Phase 6 — Subscriptions & polish

- Subscriptions over SSE first (the existing `src/api/sse.rs`); WebSocket
  (`graphql-transport-ws`) only if needed; streaming event log with cancel.
- Settings (`src/app/settings.rs`, `settings_tab.rs`): default endpoint, introspection headers,
  subscription transport.
- i18n across all locales, README/docs, screenshots.
- Full `cargo test`, snapshot refresh, `cargo fmt`/clippy.

## Risks & mitigations

- **Parser churn** → isolate it in `graphql/parse.rs`; keep the model independent of CST types.
- **Introspection payload variations** (`data.__schema`, bare `__schema`, `errors`) → normalize
  in `introspection.rs` and test with fixtures from real servers.
- **Operations without a schema** → syntax-only validation and a plain operation list; schema
  features activate once a schema is available.
- **Merging schema sources** → one "effective schema" per document with explicit precedence and
  a visible source label.
- **Subscriptions transport** → deferred to Phase 6; SSE first since the code exists.
- **tree-sitter-graphql compatibility** with the pinned gpui-kit → verified in Phase 0.
- **Large schemas** → reuse the existing `SCHEMA_PAGE_SIZE` pagination.

## Open questions

- Per-document endpoint binding, or a workspace-wide GraphQL connection list?
- Do `.graphql` operation files and schemas share a document, or should attaching a schema open
  a second tab?
- Support GET/persisted queries, or always POST?
- Multipart uploads / file variables: in or out of scope?
- Formatting: ship a GraphQL formatter, or leave formatting off initially?
