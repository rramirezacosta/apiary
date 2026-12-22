//! Protobuf (`.proto`) document analysis: compilation, model extraction and JSON mapping.
//!
//! This mirrors the shape of [`crate::spec`] for OpenAPI documents: [`analyze`] compiles the
//! in-memory document (with imports resolved from disk), reports diagnostics with source ranges,
//! and yields a [`ProtoModel`] that the preview and request tabs consume.

mod format;
mod json;
mod model;
mod parse;
mod preview;

pub use format::format_source;

#[allow(unused_imports)]
pub use json::{example_json, message_from_json, message_to_json};
#[allow(unused_imports)]
pub use model::{
    ProtoEnum, ProtoField, ProtoMessage, ProtoMethod, ProtoModel, ProtoService,
};
#[allow(unused_imports)]
pub use parse::{Analysis, Diagnostic, Severity, SourceRange, analyze};
#[allow(unused_imports)]
pub use preview::{preview_api_info, preview_operations};
