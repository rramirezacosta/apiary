//! GraphQL document support: format detection, schema parsing, validation,
//! preview and request execution.
//!
//! GraphQL documents are recognized in two shapes:
//!
//! - SDL (`.graphql` / `.gql`) written by hand.
//! - Introspection results (`__schema`) exported as JSON or YAML, which are
//!   converted to the same in-memory schema before being analyzed.

use serde_json::Value;

use crate::spec::Format;

/// Editor language identifier used for GraphQL SDL documents.
pub(crate) const LANGUAGE: &str = "graphql";

/// File extensions recognized as GraphQL documents.
pub(crate) const EXTENSIONS: &[&str] = &["graphql", "gql"];

/// Returns true when `source` is a GraphQL introspection result serialized as
/// JSON or YAML (`{ "__schema": … }` or `{ "data": { "__schema": … } }`).
pub(crate) fn looks_like_introspection(source: &str, format: Format) -> bool {
    let value = match format {
        Format::Json => serde_json::from_str::<Value>(source).ok(),
        Format::Yaml => serde_yaml::from_str::<Value>(source).ok(),
    };
    value.as_ref().is_some_and(has_introspection_schema)
}

/// Returns true when the value carries a GraphQL introspection `__schema`.
pub(crate) fn has_introspection_schema(value: &Value) -> bool {
    value.pointer("/__schema").is_some() || value.pointer("/data/__schema").is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_introspection_json() {
        let source = r#"{"data":{"__schema":{"queryType":{"name":"Query"},"types":[]}}}"#;
        assert!(looks_like_introspection(source, Format::Json));
    }

    #[test]
    fn detects_introspection_yaml() {
        let source = "data:\n  __schema:\n    queryType:\n      name: Query\n    types: []\n";
        assert!(looks_like_introspection(source, Format::Yaml));
    }

    #[test]
    fn ignores_regular_documents() {
        let openapi = r#"{"openapi":"3.1.0","paths":{}}"#;
        assert!(!looks_like_introspection(openapi, Format::Json));
        assert!(!looks_like_introspection("type Query { hello: String }", Format::Yaml));
    }
}
