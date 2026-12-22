# Working with GraphQL

Apiary treats GraphQL schemas as first-class documents next to OpenAPI specs. A
GraphQL document can be edited, validated, browsed in the preview, and called
from a request tab.

## Supported documents

- **SDL** (`.graphql` / `.gql`): `type`, `interface`, `union`, `enum`, `input`,
  `scalar`, `schema`, `directive`, and `extend` definitions.
- **Introspection results**: JSON or YAML containing `__schema` (either at the
  root or under `data`). These are recognized automatically, even when the file
  is named `.json`.

Mixed documents that also contain executable definitions (`query`,
`mutation`, `subscription`, `fragment`) keep the executable parts in the
document; the preview shows the type system.

## Preview and validation

Every root field becomes an operation in the preview:

- `Query` fields are listed under **Query**.
- `Mutation` fields are listed under **Mutation**.
- `Subscription` fields are listed under **Subscription**.

Each operation card documents its arguments, return type, and a generated
example operation. Every GraphQL type appears in the **Schemas** section, with
fields, arguments, enums, input objects, unions, and interface implementors.

Validation reports syntax errors and structural problems such as unknown type
references, duplicate fields or types, empty type definitions, invalid union
members, and root types that are missing or not object types. Problems carry
source positions, so they are underlined in the editor and listed in the
problems panel.

## Setting the endpoint

The preview and request tabs need a GraphQL endpoint URL. There are three ways
to provide one:

1. Add a comment to the SDL:

   ```graphql
   # @server https://api.example.com/graphql
   type Query {
     hello: String
   }
   ```

   `@endpoint` and `@url` work as well.

2. For introspection JSON/YAML, include a `server`, `endpoint`, `url`, or
   `servers` entry next to the introspection result.

3. Type the URL into the **Server URL override** field of a request tab.

## Executing operations

Open a root field in the preview and choose **Try it out**. The request tab
seeds a JSON body with a generated query and its variables:

```json
{
  "query": "query UserQuery($id: ID!) { user(id: $id) { id name } }",
  "variables": { "id": "" }
}
```

Edit the query or the variable values, then send. GraphQL request tabs show a
separate **Variables** editor below the body; its JSON is merged into the
`variables` field of the envelope when the request is sent (invalid JSON blocks
the send with a validation message). Field arguments also appear as rows in the
**Params** tab under **Arguments**, and those values override the variables
editor for their names. Apiary POSTs the body as
`application/json` to the endpoint exactly as entered, without appending the
synthetic preview path. Responses are shown with headers, timing, pretty and raw
views, and can be copied as cURL or saved to history.

Subscription operations additionally send `Accept: text/event-stream`. When the
endpoint answers with Server-Sent Events, the response streams into the event
log and can be canceled like any other SSE request. With a `ws://` or `wss://`
endpoint, the subscription runs over WebSocket using
`graphql-transport-ws` (or the legacy `graphql-ws` protocol when the server
selects it), and the message stream is shown in the same event log. Every
streamed event is checked for GraphQL `errors`, which are surfaced as a request
warning.

The request tab's **POST / GET** switch controls the transport. GET moves
`query`, `operationName`, `variables` and `extensions` into the URL query
string, which also covers persisted-query extensions. Generated envelopes
include `operationName` whenever the operation is named, keeping
multi-operation documents unambiguous.

The **Persisted** toggle adds `extensions.persistedQuery` (version 1 plus the
SHA-256 of the query) to the envelope and displays the hash. The first send is
hash-only; when the server answers `PersistedQueryNotFound`, Apiary retries once
with the operation text included. Hashes are remembered per document and
operation in the settings file, so they survive restarts and the toggle is
restored when the tab is reopened.

File uploads use the GraphQL multipart request convention: write
`{ "__file": "/path/to/file" }` anywhere in the variables editor (including
nested input objects and lists), or add a **File uploads** row in the body pane
with a variable path and a file picker. Apiary then sends `operations`, `map`,
and one file part per upload as `multipart/form-data`. Uploads always use POST,
even when GET is selected.

When a GraphQL document declares an endpoint, the preview header shows
**Fetch schema**: it runs the standard introspection query against that
endpoint. The fetch uses the active request tab's authentication and headers
for this document (falling back to the workspace auth settings), plus session
cookies. If the document contains executable operations, the fetched schema is
attached to it (shown as a **Schema attached** chip) so the operations are
validated and previewed against it without opening a second tab. Otherwise the
result opens as a new SDL document. The **Merge attached schema into document**
code action writes the attached types back into the editor, preserving existing
types, operations and comments.

Response checks understand GraphQL: a response containing `errors` is reported
with each error message, and a response with neither `data` nor `errors` is
flagged as invalid.

## Converting introspection to SDL

With an introspection result open, run the code action
**Convert GraphQL introspection result to SDL** from the editor. The document is
replaced by the equivalent SDL schema. Formatting an SDL document normalizes it
through the same printer; comments are collected at the top of the document
instead of being dropped.

Exporting an SDL document as JSON or YAML writes a standard introspection
result (`data.__schema`), which other GraphQL tooling can consume.

## Current limitations

- List arguments expand into indexed item rows (with add, remove and reorder
  controls); lists without a default start as a single row that becomes indexed
  when you add an item. Input objects expand into one row per leaf field.
- An attached schema participates in validation, preview and editor completions;
  it is written back only through the merge code action.
