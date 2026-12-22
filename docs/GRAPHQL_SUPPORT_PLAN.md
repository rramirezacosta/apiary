# GraphQL support

## Status

Shipped on the `graphql` branch. Apiary opens and edits GraphQL SDL and
introspection results, validates them, browses the schema in the preview, and
runs queries, mutations and subscriptions against an endpoint. See
[docs/GRAPHQL.md](GRAPHQL.md) for the user guide.

## Where things live

| Concern | Code |
|---|---|
| Language detection (`.graphql`, `.gql`, `.graphqls`) | `src/formats.rs` |
| Lexer, AST, SDL and executable parser | `src/graphql/parser.rs` |
| Schema model, introspection conversion, SDL printer, validation | `src/graphql/schema.rs` |
| Preview projection (root fields → operations, types → schemas, query templates, argument parameters) | `src/graphql/openapi.rs` |
| Completions, hover, go-to-definition | `src/graphql/lsp.rs` |
| `graphql-transport-ws` subscription client | `src/graphql/subscription.rs` |
| Analysis entry point, introspection query, envelope helpers | `src/graphql/mod.rs` |
| Validation branch, fetch-schema flow, draft persistence | `src/app/documents.rs` |
| Request execution (POST/GET, SSE, WebSocket, variables and argument merging) | `src/app/requests.rs` |
| Provider adapters for the editor | `src/openapi_lsp.rs` |
| UI strings | `locales/*.json` |

## Design decisions (as built)

1. **Third document format**: `"graphql"` is a language like `json`, `yaml` and
   `proto`; validation branches in `schedule_validation`.
2. **Own parser**: the lexer/parser is hand-written (no GraphQL crate), so SDL,
   executable definitions and introspection JSON all share one model.
3. **Reuse the preview**: a schema is projected onto an OpenAPI-shaped document,
   so `ApiInfo`, `Operation`, the schema browser and request tabs work unchanged.
   Root fields become POST operations at `/{query,mutation,subscription}/<field>`
   with arguments as `in: argument` parameters.
4. **Executable documents are first-class**: operations become preview entries
   and runnable request tabs, with or without a schema.
5. **Attached schemas**: fetching introspection on an operation document merges
   the remote schema into that document (document types win) and shares it with
   the editor providers. Schema-only documents open the SDL in a new tab.
6. **Transport**: POST by default; GET moves `query`, `operationName`,
   `variables` and `extensions` (persisted queries) into the URL. Subscriptions
   stream over SSE, or over WebSocket (`graphql-transport-ws`) for `ws(s)://`
   endpoints.

## Implemented

- SDL parsing for `type`, `interface`, `union`, `enum`, `input`, `scalar`,
  `schema`, `directive`, `extend`, descriptions and block strings.
- Executable parsing: operations, variable definitions, aliases, arguments,
  directives, inline fragments and named fragments.
- Introspection JSON/YAML → model → SDL, plus a code action to convert it.
- Validation: syntax errors, duplicate types/fields/arguments/enum values,
  unknown type references, empty definitions, invalid union members, missing or
  non-object roots, argument literal types, variable/argument compatibility,
  fragment type conditions and impossible fragment matches.
- Preview: root fields grouped by Query/Mutation/Subscription, every type in
  the schema browser, argument and response documentation.
- Editor: tree-sitter highlighting for SDL, context-aware completions (fields,
  arguments, enum values, variables, fragments, directives, types), hover
  documentation, go-to-definition (fields → types, variables → definitions,
  fragments → definitions).
- Requests: generated query + variables body, dedicated variables editor,
  argument rows, POST/GET switch, SSE and WebSocket subscriptions, GraphQL-aware
  response checks, history, cURL snippets.
- Attached schemas persist in drafts and feed completions, hover and
  definitions.

## Testing

- Unit tests in every `src/graphql/` module cover the parser, validation,
  projection, completions/hover/definitions and the subscription protocol.
- The WebSocket client is tested against a real TCP WebSocket server, including
  the subprotocol handshake.
- `cargo test`, `cargo clippy` and `cargo fmt` are clean.

## Remaining and open questions

- **Multipart file uploads** (GraphQL multipart request spec) are not supported.
- **Persisted queries** work through GET + `extensions`, but there is no UI that
  remembers a hash between attempts.
- **WebSocket transport** implements `graphql-transport-ws` only, not the
  legacy `graphql-ws` protocol.
- An attached schema is not written back into the document; it is merged at
  analysis time and persisted with the draft.
- Input objects and list arguments are edited as JSON text in the argument rows.
- Interface possible types are inferred from `implements` declarations; a schema
  that never declares them cannot expand interface selections.
- Introspection directives are parsed but not imported into the SDL model.
