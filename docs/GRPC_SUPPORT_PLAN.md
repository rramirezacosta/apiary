# gRPC support plan

## Goal

Open/edit `.proto` documents, browse gRPC services in the preview, and invoke gRPC methods
(unary + server/client/bidi streaming), backed either by local proto files or server reflection.

## Where things live today (the seams this feature plugs into)

| Concern | Current code |
|---|---|
| Document state (`Document`, `RequestTab`) | `src/app/mod.rs` (structs at ~L436/L584) |
| Validation pipeline (`spec::analyze` → `apply_analysis`) | `src/app/documents.rs` (`schedule_validation` L337, `apply_analysis` L399) |
| Preview model (`Operation`, `ApiInfo`) | `src/api/model.rs`, rendered by `src/app/views/preview/` |
| HTTP request build/send | `src/api/request.rs`, `Workspace::send_request_tab` in `src/app/requests.rs` (L956) |
| Editor language + completions | `src/formats.rs`, `src/openapi_lsp.rs` |
| i18n | `locales/*.json` via `ui_text()` |

Relevant facts: documents are plain text plus a `language`; everything OpenAPI-specific hangs off
the analysis result. gpui-kit already ships a **`tree-sitter-proto`** feature (only
`tree-sitter-yaml` is enabled in `Cargo.toml` today). There are no protobuf/gRPC crates in the
dependency tree.

## Design decisions

1. **Document kind**: add `DocumentKind { OpenApi, Proto }` to `Document`, detected from the
   `.proto` extension (and content sniffing for untitled buffers). Validation dispatches per kind;
   OpenAPI-only fields stay empty for proto documents.
2. **Proto engine**: `protox` (pure Rust, no `protoc` binary needed) compiles the document + imports
   into a `FileDescriptorSet`; `prost-reflect` provides a `DescriptorPool` for dynamic messages,
   JSON mapping, and examples.
3. **Reuse the preview, don't fork it**: map `Service → tag group`, `Method → Operation`
   (path `/pkg.Service/Method`, request body = input message, responses = output message) and extend
   `Operation` with optional gRPC metadata (full method name, streaming kind, input/output type
   names).
4. **Client**: `tonic` for transport + `tonic-reflection` for discovery, with a small dynamic codec
   bridging `prost-reflect::DynamicMessage` to tonic's low-level `Grpc` client. TLS via tonic's
   rustls transport (same native-roots approach as reqwest).
5. **Reflection documents**: when a user connects to a server, store the reflected descriptor set as
   a virtual read-only proto document, so preview, request tabs, and history all reuse one code path.
6. **Request tab protocol discriminator** rather than a parallel tab type, so server input, metadata
   rows (the existing header rows), auth, history, and response rendering are shared.
7. **Editor**: enable gpui-kit's `tree-sitter-proto`; put proto intelligence in a new
   `src/proto_lsp.rs` instead of growing `openapi_lsp.rs`.

## Phases

### Phase 0 — Dependencies & spikes (1–2 days)

- Add: `protox`, `prost`, `prost-types`, `prost-reflect` (serde), `tonic` (transport + rustls TLS),
  `tonic-reflection`, `bytes`; enable gpui-kit `tree-sitter-proto`.
- Spike A: compile multi-file protos with imports; render errors with spans.
- Spike B: `DynamicMessage` ↔ JSON roundtrip.
- Spike C: unary call + reflection service listing against an in-process tonic test server.
- **Exit:** spikes green, versions pinned in `Cargo.lock`, tree-sitter-proto renders in the editor.

### Phase 1 — Proto documents: editing

- `src/formats.rs`: `.proto → "proto"` in `language_for_path`/`language_from_string_checked`;
  skip YAML/JSON conversion paths.
- New `src/proto/` module:
  - `parse.rs` — protox compile with include paths (document dir + configured roots), errors
    mapped to `Diagnostic { severity, range }`.
  - `model.rs` — services, methods (streaming kind), messages, enums, fields, comments from source
    info.
  - `json.rs` — descriptor-driven example generation, JSON ↔ `DynamicMessage`.
- `src/app/documents.rs`: detect proto docs in `add_document`; branch in `schedule_validation` (same
  debounce/generation pattern) and add `apply_proto_analysis`; store `ProtoModel` on `Document`.
- New `src/proto_lsp.rs`: completion (keywords, declared types, fields), hover (field
  types/comments), diagnostics; wire in like the OpenAPI providers.
- `src/main.rs`: register modules; locales: new strings.
- **Exit:** `.proto` opens with highlighting, live diagnostics, completions, hover, and save works.

### Phase 2 — Preview browsing

- `src/api/model.rs`: optional gRPC fields on `Operation` (method full name, streaming kind, message
  type names).
- `src/proto/preview.rs`: descriptor → preview mapping; message schema tree reuses
  `preview/schemas.rs`.
- `src/app/views/preview/`: group endpoints by service; operation card shows streaming badge,
  input/output types, examples.
- `src/app/views/welcome.rs`: "Open .proto" affordance.
- **Exit:** browsing a proto document shows services, methods, and schemas; snapshot tests pass.

### Phase 3 — gRPC client core

- New `src/grpc/`: `transport.rs` (target parsing `host:port` / `grpc(s)://`, channel, TLS, authority,
  deadline), `reflection.rs` (list services, resolve symbol → descriptor, clear error when disabled),
  `codec.rs` (tonic `Codec` for `DynamicMessage`), `invoke.rs` (unary call capturing metadata, status,
  trailers, timing).
- Integration tests with an in-process tonic server including the reflection service.
- **Exit:** unary invocation works headlessly via both reflection and local proto.

### Phase 4 — Request tab integration (unary)

- `src/app/requests.rs`: `RequestTab` gains `protocol: RequestProtocol { Http, Grpc(..) }`;
  `build_request_tab` seeds message JSON, metadata rows, deadline; `send_request_tab` dispatches to
  the gRPC invoker and posts results back.
- `request_tab/left_pane.rs`: message editor with "fill example"/"validate", metadata rows,
  TLS/deadline; hide HTTP-only controls (content type, form rows).
- `request_tab/response_pane.rs`: status code/name + message, decoded JSON (reuse `json_tree.rs`),
  trailers, timing, hex fallback on decode failure.
- History entries + replay; `src/api/snippets.rs`: grpcurl snippets.
- **Exit:** end-to-end call from the UI against the test server.

### Phase 5 — Streaming

- Server streaming: append messages live, cancel by dropping the stream.
- Client streaming: message queue with send/complete.
- Bidirectional: interleaved send/receive log.
- Tab-level state machine + tests for each mode.
- **Exit:** all four streaming kinds exercised in tests.

### Phase 6 — Reflection UX, settings, polish

- Connect/disconnect flow, reflected service browser (virtual document), error states (reflection
  disabled, TLS mismatch, unavailable).
- Settings (`src/app/settings.rs`, `settings_tab.rs`): include paths, default TLS, deadline.
- i18n across all locales, README/docs, screenshots, accessibility labels.
- Full `cargo test`, snapshot refresh, `cargo fmt`/clippy.

## Risks & mitigations

- **Coarse protox error spans** → fall back to token scanning; surface file/line from error text.
- **tonic dynamic codec is low-level** → isolate in `src/grpc/codec.rs`, pin versions,
  integration-test.
- **Reflection often disabled in real servers** → local `.proto` is a first-class path from Phase 3.
- **Imports/include paths** → resolve relative to the document first, then configured roots.
- **Build time/binary size** → measure after Phase 0; consider an optional `grpc` cargo feature if it
  hurts.
- **tree-sitter-proto compatibility** with the pinned gpui-kit → verified in Phase 0.

## Open questions

- Cargo feature for gRPC (default-on vs optional)?
- Is gRPC-Web needed, or only native gRPC?
- `google.protobuf.Any` handling: needs a type registry; Timestamp/Duration come free via
  `prost-types`.
