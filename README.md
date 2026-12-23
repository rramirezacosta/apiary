<p align="center">
  <img src="build/icons/app_256.png" alt="Apiary logo" width="96" height="96" />
</p>

<h1 align="center">Apiary</h1>

<p align="center"><strong>A native desktop editor and API explorer for OpenAPI specifications, with experimental GraphQL and gRPC support.</strong></p>

![Apiary showing an OpenAPI document on the left and the API preview on the right](docs/screenshots/editor.png)

Apiary turns an API document into something you can actually work with: edit and validate the spec, browse it as living documentation, and call the API it describes, all from one window. OpenAPI is the primary format; GraphQL and gRPC are supported experimentally.

## Features

### Edit with confidence

OpenAPI 3.0 and 3.1 in YAML or JSON, or GraphQL SDL and introspection results, with syntax highlighting, formatting, completions, and live validation. Problems land in a single panel, so one broken reference doesn't stop you from reading the rest of the document.

### Explore your API at a glance

The API preview builds a browsable reference straight from the document: endpoints grouped by tag, filterable by method, and searchable, with schemas, request history, and connection details alongside. "Follow cursor" keeps the preview in sync with what you're editing, and every operation card shows its parameters, responses, and documentation.

### Call endpoints without leaving the spec

Try any operation from the preview or open a request tab: query and path parameters, bodies, headers, auth, and reusable variables. Responses come back with headers, timing, pretty and raw views, and a contract check that compares the response against your schema and flags mismatches. Copy the request as cURL, or save the response for later.

![Apiary request tab with parameters on the left and a JSON response on the right](docs/screenshots/request.png)

### Talk to gRPC services (experimental)

Open `.proto` files with syntax highlighting, live compiler diagnostics, completions and hover docs, then browse services and methods in the preview. Request tabs can call gRPC methods with JSON messages and metadata, covering unary, server-streaming, client-streaming and bidirectional-streaming methods, and they generate matching `grpcurl` commands. Enter a `grpc://host:port` target in the Open URL dialog to discover services through server reflection.

### GraphQL, too (experimental)

Open a `.graphql`/`.gql` schema or an introspection result (JSON or YAML) and get the same treatment: validation with source positions, root fields browsable as Query/Mutation/Subscription operations, every type in the schema browser, and Try it out posting `{ query, variables }` to your endpoint. See [docs/GRAPHQL.md](docs/GRAPHQL.md) for details.

![Apiary showing a GraphQL schema in the editor and its Query and Mutation fields in the preview](docs/screenshots/graphql-preview.png)

![GraphQL request tab with the query body, a variables editor, and file uploads](docs/screenshots/graphql-request.png)

> **Experimental:** GraphQL and gRPC support are newer than the OpenAPI workflow. Document handling, request tabs and generated previews for them may change between releases.

### Make it yours

Choose from 35 built-in light and dark themes, switch on Vim mode, and use the interface in English, Spanish, Portuguese (Brazil), French, German, Japanese, Simplified Chinese, Russian, Korean, Esperanto, or Italian.

![A selection of Apiary themes in light and dark variants](docs/screenshots/themes.png)

## Install

Download a build for your platform from [Releases](https://github.com/rramirezacosta/apiary/releases):

- **macOS** &mdash; `.dmg`
- **Windows** &mdash; installer (`.msi`) or portable `.zip`
- **Linux** &mdash; `.deb` package or AppImage

## Quick start

1. Open a document: drop in a YAML, JSON, GraphQL, or `.proto` file, open a URL, or start from a blank API.
2. Browse the endpoints in the API preview and pick an operation.
3. Hit **Try it out**, fill in the parameters, and send the request.

## Development

Apiary is written in Rust. Install the toolchain from [rustup.rs](https://rustup.rs), then:

```sh
git clone https://github.com/rramirezacosta/apiary.git
cd apiary
cargo run
```

Run the test suite with `cargo test`. On Linux you'll need the usual Wayland, Vulkan, and fontconfig development packages. Release packages (`.deb`, `.rpm`, AppImage, and Windows `.msi`/`.zip`) are built in `.github/workflows/release.yml`.

## Translating

The interface is translated at runtime from JSON tables in `locales/`. To add or update a language, see [docs/TRANSLATING.md](docs/TRANSLATING.md).

## License

Apiary is licensed under the [GNU General Public License v3.0 or later](LICENSE) (`GPL-3.0-or-later`).
