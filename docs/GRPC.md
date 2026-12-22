# gRPC support

Apiary can open protobuf documents, browse their services, and call gRPC methods.

## Opening a `.proto` document

Open a `.proto` file like any other document (file dialog, drag and drop, or CLI path). The
editor provides:

- protobuf syntax highlighting,
- live compiler diagnostics from the embedded `protox` compiler,
- completions for keywords, scalar types and types declared in the document,
- hover docs for types and declarations.

Imports resolve relative to the document's directory first. Extra include roots can be set
in **Settings → Requests → Proto include paths** as a comma-separated list of directories
(press Enter to apply). Standard `google/protobuf/*.proto` imports are built in.

## Browsing services

The API preview lists every service in the document as a group and every method as an
operation. Operations show the streaming kind (unary, server streaming, client streaming,
bidirectional streaming), the request and response message types, and the message schemas.

## Calling methods

Use **Try it out** on a method. The request tab offers:

- **Target**: the server address, e.g. `localhost:50051`, `grpc://host:port` or
  `grpcs://host:port` (TLS). `http://` and `https://` are accepted too.
- **Message body**: the request message as JSON using the standard proto3 JSON mapping,
  seeded with an example generated from the descriptor.
- **Metadata**: header rows become gRPC metadata. Auth modes add the matching
  `authorization` metadata.
- **Deadline**: requests time out after the configured request timeout.

Responses show the gRPC status code and name, response metadata, timing, and decoded
messages as JSON.

### Streaming

- **Server streaming** responses append messages to the response pane as they arrive; use
  **Cancel Request** to stop.
- **Client streaming** and **bidirectional** tabs keep **Send** enabled while the stream is
  open, so each send appends another request message. **Complete stream** half-closes the
  request side so the server can finish.

## Server reflection

Enter `grpc://host:port` (or `grpcs://host:port`) in the **Open URL** dialog to connect to a
server that exposes
[gRPC server reflection](https://github.com/grpc/grpc/blob/master/doc/server-reflection.md).
Apiary lists the server's services by reflection and opens them as a read-only document you
can browse and call. Both `grpc.reflection.v1` and `v1alpha` are supported.

## Limitations

- gRPC-Web is not supported; calls use native HTTP/2 gRPC.
- Binary (`-bin`) request metadata is not supported yet (binary response metadata is shown
  base64-encoded).
- TLS uses the system's native root certificates; custom CA certificates are not
  configurable yet.
- `google.protobuf.Any` renders with the types known to the resolved descriptor pool.
