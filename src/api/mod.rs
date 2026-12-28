//! OpenAPI model extraction, request building, snippets, schema examples, and contract validation.

mod contract;
mod cookies;
mod curl;
mod model;
mod request;
mod schema;
mod snippets;
mod sse;

#[allow(unused_imports)]
pub use contract::{ContractIssue, ResponseContractReport, validate_response_against_operation};
#[allow(unused_imports)]
pub use cookies::{CookieJar, StoredCookie};
#[allow(unused_imports)]
pub use curl::{ParsedCurl, ParsedCurlAuth, curl_to_openapi_yaml, parse_curl};
#[allow(unused_imports)]
pub use model::{
    ApiInfo, GrpcOperation, OAuthFlow, Operation, Parameter, Response, SecurityScheme, ServerInfo,
    ServerVariable, TagInfo, api_info, api_info_with_base, operations, operations_with_base,
};
#[allow(unused_imports)]
pub use request::{
    AuthInput, BuiltRequest, MultipartField, MultipartValue, RequestExtras, apply_auth,
    build_request, build_request_with_extras, encode_form_urlencoded, encode_multipart_form,
    guess_mime_type, is_sensitive_name, redact_json_body, redact_sensitive_url,
    safe_url_for_display, substitute_env_vars,
};
pub use schema::{
    format_example_for_media_type, media_type_example, operation_schema_references, schema_lines,
};
#[allow(unused_imports)]
pub use snippets::{curl_snippet, request_snippets};
#[allow(unused_imports)]
pub use sse::{SseEvent, SseParser, is_sse_content_type};

#[cfg(test)]
mod tests {
    use super::{
        AuthInput, RequestExtras, api_info, build_request, build_request_with_extras, curl_snippet,
        format_example_for_media_type, media_type_example, operation_schema_references, operations,
        redact_sensitive_url, request_snippets, schema_lines,
    };
    use serde_json::json;

    #[test]
    fn extracts_operation_metadata_and_inherits_path_parameters() {
        let spec = json!({
            "info": {"title": "Pet API", "version": "1.0"},
            "servers": [{"url": "https://{region}.example.test/v1", "variables": {"region": {"default": "us"}}}],
            "paths": {"/pets/{id}": {
                "parameters": [{"name": "id", "in": "path", "required": true, "schema": {"type": "integer"}}],
                "get": {"summary": "Get a pet", "responses": {"200": {
                    "description": "OK",
                    "headers": {"X-Rate-Limit": {"description": "Remaining calls"}},
                    "content": {"application/json": {"schema": {"type": "object"}}}
                }}}
            }}
        });
        let info = api_info(&spec);
        assert_eq!(info.title, "Pet API");
        assert_eq!(info.servers[0], "https://us.example.test/v1");
        let operations = operations(&spec);
        assert_eq!(operations.len(), 1);
        assert_eq!(operations[0].parameters[0].name, "id");
        assert_eq!(operations[0].responses[0].status, "200");
        assert_eq!(operations[0].responses[0].headers[0].0, "X-Rate-Limit");
        assert!(
            operations[0].responses[0].content[0]
                .1
                .get("schema")
                .is_some()
        );
    }

    #[test]
    fn collects_nested_schema_references_from_operation_inputs_and_outputs() {
        let spec = json!({
            "paths": {"/pets/{id}": {
                "get": {
                    "parameters": [{
                        "name": "id",
                        "in": "path",
                        "required": true,
                        "schema": {"$ref": "#/components/schemas/Pet"}
                    }],
                    "responses": {"200": {
                        "description": "OK",
                        "content": {"application/json": {"schema": {
                            "type": "array",
                            "items": {"$ref": "#/components/schemas/Pet~1Record"}
                        }}}
                    }}
                },
                "post": {
                    "requestBody": {
                        "content": {"application/json": {"schema": {
                            "$ref": "#/components/schemas/Pet"
                        }}}
                    },
                    "responses": {}
                }
            }}
        });
        let operations = operations(&spec);

        assert_eq!(
            operation_schema_references(&operations[0]),
            vec!["Pet".to_string(), "Pet/Record".to_string()]
        );
        assert_eq!(operation_schema_references(&operations[1]), vec!["Pet"]);
    }

    #[test]
    fn resolves_local_parameter_refs_and_serializes_parameter_styles() {
        let spec = json!({
            "components": {"parameters": {
                "Labels": {
                    "name": "labels",
                    "in": "query",
                    "style": "form",
                    "explode": true,
                    "schema": {"type": "array"}
                },
                "Filter": {
                    "name": "filter",
                    "in": "query",
                    "style": "deepObject",
                    "explode": true,
                    "schema": {"type": "object"}
                }
            }},
            "paths": {"/items": {"get": {"parameters": [
                {"$ref": "#/components/parameters/Labels"},
                {"$ref": "#/components/parameters/Filter"}
            ]}}}
        });
        let operation = operations(&spec).remove(0);
        let request = build_request(
            &operation,
            "https://example.test",
            r#"{"labels":["red","blue"],"filter":{"role":"admin","active":true}}"#,
            "",
            "",
            AuthInput::None,
        )
        .unwrap();
        assert_eq!(
            request.url.query().unwrap(),
            "filter%5Brole%5D=admin&filter%5Bactive%5D=true&labels=red&labels=blue"
        );
    }

    #[test]
    fn serializes_space_delimited_query_arrays() {
        let spec = json!({
            "paths": {"/items": {"get": {"parameters": [{
                "name": "colors",
                "in": "query",
                "style": "spaceDelimited",
                "schema": {"type": "array"}
            }]}}}
        });
        let operation = operations(&spec).remove(0);
        let request = build_request(
            &operation,
            "https://example.test",
            r#"{"colors":["red","blue"]}"#,
            "",
            "",
            AuthInput::None,
        )
        .unwrap();
        assert_eq!(
            request
                .url
                .query_pairs()
                .find(|(name, _)| name == "colors")
                .unwrap()
                .1,
            "red blue"
        );
    }

    #[test]
    fn path_styles_keep_delimiters_separate_from_parameter_values() {
        let spec = json!({
            "paths": {"/items/{tags}/{id}": {"get": {"parameters": [
                {"name": "tags", "in": "path", "required": true, "schema": {"type": "array"}},
                {"name": "id", "in": "path", "required": true, "schema": {"type": "string"}}
            ]}}}
        });
        let operation = operations(&spec).remove(0);
        let request = build_request(
            &operation,
            "https://example.test",
            r#"{"tags":["red","blue"],"id":"a,b"}"#,
            "",
            "",
            AuthInput::None,
        )
        .unwrap();
        assert_eq!(request.url.path(), "/items/red,blue/a%2Cb");
    }

    #[test]
    fn applies_auth_to_introspection_endpoints() {
        let mut url = "https://api.test/graphql".to_string();
        let mut headers = Vec::new();
        super::apply_auth("bearer", "", " token ", &mut url, &mut headers);
        assert_eq!(
            headers,
            vec![("Authorization".to_string(), "Bearer token".to_string())]
        );
        assert_eq!(url, "https://api.test/graphql");

        let mut query_url = "https://api.test/graphql?x=1".to_string();
        let mut query_headers = Vec::new();
        super::apply_auth("query", "key", "a b", &mut query_url, &mut query_headers);
        assert!(query_url.ends_with("&key=a+b"));
        assert!(query_headers.is_empty());

        let mut cookie_headers = Vec::new();
        super::apply_auth("cookie", "session", "abc", &mut url, &mut cookie_headers);
        assert_eq!(cookie_headers[0].1, "session=abc");
    }

    #[test]
    fn empty_operation_path_keeps_the_server_url_exact() {
        let spec = json!({
            "paths": {"/graphql": {"post": {}}}
        });
        let mut operation = operations(&spec).remove(0);
        operation.path.clear();
        let request = build_request(
            &operation,
            "https://example.test/graphql",
            "",
            r#"{"query":"{ hello }"}"#,
            "application/json",
            AuthInput::None,
        )
        .unwrap();
        assert_eq!(request.url.as_str(), "https://example.test/graphql");
    }

    #[test]
    fn extracts_tag_descriptions_and_operation_security() {
        let spec = json!({
            "info": {"title": "Pet API", "version": "1.0"},
            "tags": [{"name": "pet", "description": "Everything about your Pets"}],
            "security": [{"petstore_auth": ["read:pets"]}],
            "paths": {
                "/pets": {"get": {"tags": ["pet"]}},
                "/login": {"post": {"tags": ["user"], "security": []}}
            }
        });
        let info = api_info(&spec);
        assert_eq!(info.tags.len(), 1);
        assert_eq!(info.tags[0].name, "pet");
        assert_eq!(info.tags[0].description, "Everything about your Pets");
        let operations = operations(&spec);
        assert!(
            operations
                .iter()
                .find(|operation| operation.path == "/pets")
                .unwrap()
                .secured
        );
        assert!(
            !operations
                .iter()
                .find(|operation| operation.path == "/login")
                .unwrap()
                .secured
        );
    }

    #[test]
    fn builds_encoded_request_and_redacts_auth_in_curl_snippet() {
        let spec = json!({
            "paths": {"/pets/{id}": {"get": {"parameters": [
                {"name": "id", "in": "path", "required": true},
                {"name": "verbose", "in": "query"},
                {"name": "X-Trace", "in": "header"}
            ]}}}
        });
        let operation = operations(&spec).remove(0);
        let request = build_request(
            &operation,
            "https://example.test/api",
            r#"{"path.id":"a/b","query.verbose":true,"header.X-Trace":"trace"}"#,
            "",
            "",
            AuthInput::Bearer("top-secret"),
        )
        .unwrap();
        assert_eq!(
            request.url.as_str(),
            "https://example.test/api/pets/a%2Fb?verbose=true"
        );
        assert!(request.headers.iter().any(|(name, _)| name == "x-trace"));
        assert!(!curl_snippet(&request).contains("top-secret"));
        assert!(curl_snippet(&request).contains("<REDACTED>"));
    }

    #[test]
    fn rejects_missing_required_parameters_and_unsupported_servers() {
        let spec = json!({"paths": {"/pets/{id}": {"get": {"parameters": [
            {"name": "id", "in": "path", "required": true}
        ]}}}});
        let operation = operations(&spec).remove(0);
        assert!(
            build_request(
                &operation,
                "https://example.test",
                "{}",
                "",
                "",
                AuthInput::None
            )
            .unwrap_err()
            .contains("Missing required path parameter")
        );
        assert!(
            build_request(
                &operation,
                "file:///tmp",
                r#"{"id":1}"#,
                "",
                "",
                AuthInput::None
            )
            .unwrap_err()
            .contains("Only HTTP and HTTPS")
        );
    }

    #[test]
    fn renders_nested_schema_with_required_fields_and_cycle_safe_references() {
        let schema = json!({
            "type": "object", "required": ["id"],
            "properties": {"id": {"type": "integer", "format": "int64"}, "friend": {"$ref": "#/components/schemas/Pet"}}
        });
        let lines = schema_lines("Pet", &schema, &[("Pet".to_string(), schema.clone())]);
        assert!(
            lines
                .iter()
                .any(|line| line.contains("id *: integer (int64)"))
        );
        assert!(lines.iter().any(|line| line.contains("cycle omitted")));
    }

    #[test]
    fn redacts_sensitive_query_parameters_and_json_body_fields() {
        let url = url::Url::parse("https://example.test?api_key=secret&limit=5").unwrap();
        let redacted = redact_sensitive_url(&url);
        assert!(redacted.contains("api_key=%3CREDACTED%3E"));
        assert!(redacted.contains("limit=5"));
        let spec = json!({"paths": {"/login": {"post": {}}}});
        let operation = operations(&spec).remove(0);
        let request = build_request(
            &operation,
            "https://example.test",
            "{}",
            r#"{"username":"alice","password":"secret"}"#,
            "application/json",
            AuthInput::None,
        )
        .unwrap();
        let snippet = curl_snippet(&request);
        assert!(snippet.contains("<REDACTED>"));
        assert!(!snippet.contains("secret"));
    }

    #[test]
    fn redacts_userinfo_and_sensitive_path_values_in_import_urls() {
        let url = url::Url::parse(
            "https://alice:password@example.test/v1/access_token/super-secret?api_key=query-secret#token=fragment-secret",
        )
        .unwrap();
        let redacted = redact_sensitive_url(&url);
        assert!(!redacted.contains("alice"));
        assert!(!redacted.contains("password"));
        assert!(!redacted.contains("super-secret"));
        assert!(!redacted.contains("query-secret"));
        assert!(!redacted.contains("fragment-secret"));
        assert!(redacted.contains("REDACTED"));
    }

    #[test]
    fn supports_basic_and_api_key_auth_without_exposing_credentials_in_snippets() {
        let spec = json!({"paths": {"/private": {"get": {}}}});
        let operation = operations(&spec).remove(0);
        let api_key = build_request(
            &operation,
            "https://example.test",
            "{}",
            "",
            "",
            AuthInput::ApiKey {
                location: "query",
                name: "api_key",
                value: "query-secret",
            },
        )
        .unwrap();
        assert!(api_key.url.as_str().contains("api_key=query-secret"));
        assert!(
            request_snippets(&api_key)
                .iter()
                .all(|(_, snippet)| !snippet.contains("query-secret"))
        );

        let basic = build_request(
            &operation,
            "https://example.test",
            "{}",
            "",
            "",
            AuthInput::Basic("alice:password"),
        )
        .unwrap();
        assert!(basic.headers.iter().any(|(name, value)| {
            name == "authorization" && value.to_str().unwrap().starts_with("Basic ")
        }));
        assert!(
            request_snippets(&basic)
                .iter()
                .all(|(_, snippet)| !snippet.contains("password"))
        );
    }

    #[test]
    fn redacts_sensitive_path_parameters_in_all_generated_urls() {
        let spec = json!({
            "paths": {"/sessions/{access_token}": {"get": {"parameters": [
                {"name": "access_token", "in": "path", "required": true}
            ]}}}
        });
        let operation = operations(&spec).remove(0);
        let request = build_request(
            &operation,
            "https://example.test",
            r#"{"path.access_token":"super-secret"}"#,
            "",
            "",
            AuthInput::None,
        )
        .unwrap();
        assert!(request.url.as_str().contains("super-secret"));
        assert!(!request.safe_url.contains("super-secret"));
        assert!(request.safe_url.contains("REDACTED"));
        assert!(
            request_snippets(&request)
                .iter()
                .all(|(_, snippet)| !snippet.contains("super-secret"))
        );
    }

    #[test]
    fn enforces_required_request_body_and_uses_content_type_override() {
        let spec = json!({
            "paths": {"/items": {"post": {"requestBody": {
                "required": true,
                "content": {"application/json": {"schema": {"type": "object"}}}
            }}}}
        });
        let operation = operations(&spec).remove(0);
        assert!(
            build_request(
                &operation,
                "https://example.test",
                "{}",
                "",
                "",
                AuthInput::None
            )
            .unwrap_err()
            .contains("requires a request body")
        );

        let request = build_request(
            &operation,
            "https://example.test",
            "{}",
            r#"{"name":"new"}"#,
            "application/vnd.example+json",
            AuthInput::None,
        )
        .unwrap();
        assert!(request.headers.iter().any(|(name, value)| {
            name == "content-type" && value == "application/vnd.example+json"
        }));
    }

    #[test]
    fn adds_custom_query_and_headers_without_leaking_secrets_in_safe_url() {
        let spec =
            json!({"paths": {"/items": {"get": {"responses": {"200": {"description": "OK"}}}}}});
        let operation = operations(&spec).remove(0);
        let request = build_request_with_extras(
            &operation,
            "https://example.test",
            "{}",
            "",
            "",
            AuthInput::None,
            RequestExtras {
                query: &[
                    ("q".to_string(), "bruno".to_string()),
                    ("api_key".to_string(), "super-secret".to_string()),
                ],
                headers: &[("X-Request-Id".to_string(), "abc-123".to_string())],
            },
        )
        .unwrap();
        assert!(request.url.as_str().contains("q=bruno"));
        assert!(request.url.as_str().contains("super-secret"));
        assert!(!request.safe_url.contains("super-secret"));
        assert!(request.safe_url.contains("REDACTED"));
        assert!(
            request
                .headers
                .iter()
                .any(|(name, value)| { name.as_str() == "x-request-id" && value == "abc-123" })
        );
    }

    #[test]
    fn generates_request_examples_per_media_type() {
        let schemas = vec![
            (
                "Pet".to_string(),
                json!({
                    "type": "object",
                    "properties": {
                        "id": {"type": "integer", "example": 10},
                        "name": {"type": "string", "example": "doggie"},
                        "tags": {"type": "array", "items": {"$ref": "#/components/schemas/Tag"}},
                        "status": {"type": "string", "enum": ["available", "pending"]}
                    }
                }),
            ),
            (
                "Tag".to_string(),
                json!({
                    "type": "object",
                    "properties": {
                        "id": {"type": "integer"},
                        "name": {"type": "string"}
                    }
                }),
            ),
        ];
        let media = json!({"schema": {"$ref": "#/components/schemas/Pet"}});
        let example = media_type_example(&media, &schemas).unwrap();
        assert_eq!(example["id"], 10);
        assert_eq!(example["name"], "doggie");
        assert_eq!(example["status"], "available");
        assert_eq!(example["tags"][0]["id"], 0);

        let json_text =
            format_example_for_media_type("application/json", &example, media.get("schema"));
        assert!(json_text.contains("\"name\": \"doggie\""));

        let xml_text =
            format_example_for_media_type("application/xml", &example, media.get("schema"));
        assert!(xml_text.starts_with("<Pet>"));
        assert!(xml_text.contains("<name>doggie</name>"));

        let form_text = format_example_for_media_type(
            "application/x-www-form-urlencoded",
            &example,
            media.get("schema"),
        );
        assert!(form_text.contains("name=doggie"));
        assert!(form_text.contains("status=available"));
    }

    #[test]
    fn resolves_server_variables_env_vars_and_webhooks() {
        use super::substitute_env_vars;
        use std::collections::HashMap;
        let doc = json!({
            "openapi": "3.1.0",
            "info": {"title": "Hooks API", "version": "1.0.0"},
            "servers": [{
                "url": "https://{env}.api.example.com/{version}",
                "description": "Parameterized server",
                "variables": {
                    "env": {"default": "staging", "enum": ["staging", "prod"]},
                    "version": {"default": "v1"}
                }
            }],
            "webhooks": {
                "orderCreated": {
                    "post": {
                        "summary": "Order created webhook",
                        "callbacks": {"onAck": {}},
                        "responses": {"200": {"description": "OK"}}
                    }
                }
            }
        });
        let info = api_info(&doc);
        assert_eq!(info.server_infos.len(), 1);
        assert_eq!(info.server_infos[0].variables.len(), 2);
        let mut overrides = HashMap::new();
        overrides.insert("env".to_string(), "prod".to_string());
        assert_eq!(
            info.server_infos[0].resolve(&overrides),
            "https://prod.api.example.com/v1"
        );

        let ops = operations(&doc);
        assert_eq!(ops.len(), 1);
        assert!(ops[0].is_webhook);
        assert_eq!(ops[0].callbacks, vec!["onAck".to_string()]);

        let substituted = substitute_env_vars(
            "https://{{host}}/items?key={{api_key}}",
            &[
                ("host".to_string(), "example.test".to_string()),
                ("api_key".to_string(), "123".to_string()),
            ],
        );
        assert_eq!(substituted, "https://example.test/items?key=123");
    }

    #[test]
    fn validates_response_contract_against_openapi_schema() {
        use super::validate_response_against_operation;
        let doc = json!({
            "openapi": "3.1.0",
            "info": {"title": "Pets", "version": "1.0.0"},
            "paths": {
                "/pets/{id}": {
                    "get": {
                        "summary": "Get pet",
                        "responses": {
                            "200": {
                                "description": "OK",
                                "content": {
                                    "application/json": {
                                        "schema": {"$ref": "#/components/schemas/Pet"}
                                    }
                                }
                            }
                        }
                    }
                }
            },
            "components": {
                "schemas": {
                    "Pet": {
                        "type": "object",
                        "required": ["id", "name"],
                        "properties": {
                            "id": {"type": "integer"},
                            "name": {"type": "string"}
                        }
                    }
                }
            }
        });
        let info = api_info(&doc);
        let op = &operations(&doc)[0];
        let headers = vec![(
            "content-type".to_string(),
            "application/json; charset=utf-8".to_string(),
        )];

        let ok = validate_response_against_operation(
            op,
            &info.schemas,
            "200",
            &headers,
            r#"{"id": 1, "name": "Rex"}"#,
        );
        assert!(ok.issues.is_empty(), "{:?}", ok.issues);
        assert_eq!(ok.matched_status.as_deref(), Some("200"));

        let bad = validate_response_against_operation(
            op,
            &info.schemas,
            "200",
            &headers,
            r#"{"id": "not-an-int"}"#,
        );
        assert!(bad.issues.iter().any(|i| i.path == "$.name"));
        assert!(bad.issues.iter().any(|i| i.path == "$.id"));

        let wrong_status =
            validate_response_against_operation(op, &info.schemas, "500", &headers, "{}");
        assert!(wrong_status.issues.iter().any(|i| i.path == "status"));
    }

    #[test]
    fn parses_multiline_curl_with_headers_auth_query_and_json_body() {
        let cmd = r#"
            curl -sSL -X POST 'https://api.example.com:8443/v1/chat/completions?stream=true&model=gpt' \
              -H 'Authorization: Bearer secret-token-123' \
              -H 'Content-Type: application/json' \
              -H 'Accept: text/event-stream' \
              --compressed \
              --data-raw '{"model":"gpt","stream":true,"temperature":0.7}'
        "#;
        let parsed = super::parse_curl(cmd).expect("curl should parse");
        assert_eq!(parsed.method, "POST");
        assert_eq!(parsed.server_url, "https://api.example.com:8443");
        assert_eq!(parsed.path, "/v1/chat/completions");
        assert_eq!(
            parsed.query_params,
            vec![
                ("stream".to_string(), "true".to_string()),
                ("model".to_string(), "gpt".to_string()),
            ]
        );
        assert_eq!(
            parsed.auth,
            super::ParsedCurlAuth::Bearer("secret-token-123".to_string())
        );
        assert_eq!(parsed.content_type.as_deref(), Some("application/json"));
        assert_eq!(
            parsed.headers,
            vec![("Accept".to_string(), "text/event-stream".to_string())]
        );
        assert!(parsed.body.as_deref().unwrap().contains("\"stream\":true"));

        let yaml = super::curl_to_openapi_yaml(&parsed);
        let doc: serde_json::Value = serde_yaml::from_str(&yaml).expect("valid yaml");
        let info = api_info(&doc);
        assert_eq!(info.servers, vec!["https://api.example.com:8443"]);
        let ops = operations(&doc);
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0].method, "POST");
        assert_eq!(ops[0].path, "/v1/chat/completions");
        assert_eq!(ops[0].parameters.len(), 2);
        assert_eq!(ops[0].responses[0].content[0].0, "text/event-stream");
    }

    #[test]
    fn parses_curl_get_flag_basic_auth_and_json_shorthand() {
        let get_cmd =
            "curl -G -u alice:wonderland https://api.example.com/search -d 'q=rust+sse&limit=10'";
        let parsed = super::parse_curl(get_cmd).expect("get curl should parse");
        assert_eq!(parsed.method, "GET");
        assert_eq!(
            parsed.auth,
            super::ParsedCurlAuth::Basic("alice:wonderland".to_string())
        );
        assert_eq!(parsed.body, None);
        assert_eq!(
            parsed.query_params,
            vec![
                ("q".to_string(), "rust sse".to_string()),
                ("limit".to_string(), "10".to_string()),
            ]
        );

        let json_cmd = r#"curl --json '{"ok":true}' https://api.example.com/ping"#;
        let parsed = super::parse_curl(json_cmd).expect("json curl should parse");
        assert_eq!(parsed.method, "POST");
        assert_eq!(parsed.content_type.as_deref(), Some("application/json"));
        assert!(
            parsed
                .headers
                .iter()
                .any(|(k, v)| k == "Accept" && v == "application/json")
        );

        assert!(super::parse_curl("").is_err());
        assert!(super::parse_curl("curl -H 'X-Test: 1'").is_err());
        assert!(super::parse_curl("curl 'https://unterminated").is_err());
    }

    #[test]
    fn parses_incremental_sse_stream_across_chunk_boundaries() {
        assert!(super::is_sse_content_type(Some("text/event-stream")));
        assert!(super::is_sse_content_type(Some(
            "Text/Event-Stream; charset=utf-8"
        )));
        assert!(!super::is_sse_content_type(Some("application/json")));
        assert!(!super::is_sse_content_type(None));

        let mut parser = super::SseParser::new();
        // UTF-8 BOM + comment + split CRLF + multi-line data
        let c1 = b"\xEF\xBB\xBF: keep-alive\r\nevent: delta\r\nid: 42\r";
        let c2 = b"\ndata: {\"text\":\"hi\"}\r\ndata: second line\r\n\r\n";
        let c3 = b"retry: 3000\ndata: [DONE]";

        assert!(parser.feed(c1, 10).is_empty());
        let evs = parser.feed(c2, 25);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].index, 1);
        assert_eq!(evs[0].event_type, "delta");
        assert_eq!(evs[0].id.as_deref(), Some("42"));
        assert_eq!(evs[0].data, "{\"text\":\"hi\"}\nsecond line");
        assert_eq!(evs[0].elapsed_ms, 25);

        assert!(parser.feed(c3, 40).is_empty());
        let tail = parser.finish(50);
        assert_eq!(tail.len(), 1);
        assert_eq!(tail[0].index, 2);
        assert_eq!(tail[0].event_type, "message");
        assert_eq!(tail[0].data, "[DONE]");
        assert_eq!(tail[0].retry, Some(3000));
    }

    #[test]
    fn cookie_jar_stores_matches_expires_and_rejects_foreign_domains() {
        let mut jar = super::CookieJar::new();
        let login_url = url::Url::parse("https://api.example.com/v1/login").unwrap();
        jar.store_from_headers(
            &login_url,
            &[
                "session=abc123; Path=/; HttpOnly; Secure; Max-Age=3600".to_string(),
                "theme=dark; Domain=.example.com; Path=/v1".to_string(),
                "evil=nope; Domain=other.com; Path=/".to_string(),
            ],
            1000,
        );
        assert_eq!(jar.len(1000), 2);

        // HTTPS matching host & path gets both (longest path first: /v1 before /).
        let api_url = url::Url::parse("https://api.example.com/v1/users").unwrap();
        assert_eq!(
            jar.cookie_header_for_url(&api_url, 1100).as_deref(),
            Some("theme=dark; session=abc123")
        );

        // Plain HTTP omits Secure cookie.
        let http_url = url::Url::parse("http://api.example.com/v1/users").unwrap();
        assert_eq!(
            jar.cookie_header_for_url(&http_url, 1100).as_deref(),
            Some("theme=dark")
        );

        // Subdomain gets Domain=.example.com cookie, not host-only session cookie.
        let sub_url = url::Url::parse("https://sub.example.com/v1/items").unwrap();
        assert_eq!(
            jar.cookie_header_for_url(&sub_url, 1100).as_deref(),
            Some("theme=dark")
        );

        // After expiry, session cookie is excluded.
        assert_eq!(
            jar.cookie_header_for_url(&api_url, 5000).as_deref(),
            Some("theme=dark")
        );

        // Max-Age=0 deletes cookie immediately.
        jar.store_from_headers(
            &login_url,
            &["theme=; Domain=.example.com; Path=/v1; Max-Age=0".to_string()],
            1200,
        );
        assert_eq!(jar.cookie_header_for_url(&sub_url, 1200), None);
    }

    #[test]
    fn encodes_multipart_form_and_urlencoded_bodies_and_redacts_curl_snippets() {
        let encoded = super::encode_form_urlencoded(&[
            ("grant_type".to_string(), "client_credentials".to_string()),
            ("scope".to_string(), "read write".to_string()),
        ]);
        assert_eq!(encoded, "grant_type=client_credentials&scope=read+write");

        assert_eq!(super::guess_mime_type("avatar.png"), "image/png");
        assert_eq!(super::guess_mime_type("report.PDF"), "application/pdf");
        assert_eq!(
            super::guess_mime_type("data.bin"),
            "application/octet-stream"
        );

        let bytes = super::encode_multipart_form(
            &[
                super::MultipartField {
                    name: "title".to_string(),
                    value: super::MultipartValue::Text("hello".to_string()),
                },
                super::MultipartField {
                    name: "file".to_string(),
                    value: super::MultipartValue::File {
                        filename: "doc.txt".to_string(),
                        content_type: "text/plain; charset=utf-8".to_string(),
                        bytes: b"abc".to_vec(),
                    },
                },
            ],
            "BOUND",
        );
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains(
            "--BOUND\r\nContent-Disposition: form-data; name=\"title\"\r\n\r\nhello\r\n"
        ));
        assert!(text.contains("Content-Disposition: form-data; name=\"file\"; filename=\"doc.txt\"\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nabc\r\n"));
        assert!(text.ends_with("--BOUND--\r\n"));

        let req = super::BuiltRequest {
            method: reqwest::Method::POST,
            url: url::Url::parse("https://api.example.com/upload").unwrap(),
            safe_url: "https://api.example.com/upload".to_string(),
            headers: Vec::new(),
            body: None,
            raw_body_bytes: None,
            multipart_fields: vec![
                ("api_secret".to_string(), "topsecret".to_string(), false),
                ("file".to_string(), "/tmp/doc.txt".to_string(), true),
            ],
        };
        let curl = curl_snippet(&req);
        assert!(curl.contains("-F 'api_secret=<REDACTED>'"));
        assert!(curl.contains("-F 'file=@/tmp/doc.txt'"));
    }

    #[test]
    fn redacts_urls_without_corrupting_hosts_or_ported_paths() {
        let plain = url::Url::parse("https://api.example.com/v1/pets").unwrap();
        assert_eq!(
            redact_sensitive_url(&plain),
            "https://api.example.com/v1/pets"
        );

        let ported =
            url::Url::parse("https://api.example.com:8443/v1/token/super-secret?key=abc").unwrap();
        assert_eq!(
            redact_sensitive_url(&ported),
            "https://api.example.com:8443/v1/token/%3CREDACTED%3E?key=%3CREDACTED%3E"
        );

        let first_seg =
            url::Url::parse("https://api.example.com/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/items")
                .unwrap();
        assert_eq!(
            redact_sensitive_url(&first_seg),
            "https://api.example.com/%3CREDACTED%3E/items"
        );
    }

    #[test]
    fn sanitizes_snippets_multipart_and_env_substitution() {
        let req = super::BuiltRequest {
            method: reqwest::Method::GET,
            url: url::Url::parse("https://api.example.com/it's").unwrap(),
            safe_url: "https://api.example.com/it's\u{2019}ok".to_string(),
            headers: Vec::new(),
            body: None,
            raw_body_bytes: None,
            multipart_fields: Vec::new(),
        };
        let curl = curl_snippet(&req);
        assert!(curl.contains("'https://api.example.com/it'\\''s\u{2019}ok'"));
        let ps = request_snippets(&req)
            .into_iter()
            .find(|(name, _)| *name == "PowerShell")
            .unwrap()
            .1;
        assert!(ps.contains("it''s\u{2019}\u{2019}ok"));

        let mp = super::encode_multipart_form(
            &[super::MultipartField {
                name: "a\r\nInjected: 1".to_string(),
                value: super::MultipartValue::Text("ok".to_string()),
            }],
            "B",
        );
        let mp_text = String::from_utf8(mp).unwrap();
        assert!(!mp_text.contains("\r\nInjected:"));
        assert!(mp_text.contains("name=\"a%0D%0AInjected: 1\""));

        let substituted = super::substitute_env_vars(
            "{{a}}-{{b}}",
            &[
                ("a".to_string(), "{{b}}".to_string()),
                ("b".to_string(), "SECOND".to_string()),
            ],
        );
        assert_eq!(substituted, "{{b}}-SECOND");

        // Multibyte UTF-8 in Authorization header must not panic when checking prefixes.
        let parsed =
            super::parse_curl("curl -H 'Authorization: 日本語トークン' https://api.example.com")
                .expect("parses multibyte auth header");
        assert!(
            parsed
                .headers
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("authorization"))
        );
    }

    #[test]
    fn enforces_rfc6265_cookie_rules_and_expires() {
        let mut jar = super::CookieJar::new();
        let https = url::Url::parse("https://api.example.com/v1/login").unwrap();
        let http = url::Url::parse("http://api.example.com/v1/login").unwrap();
        let ip = url::Url::parse("https://10.0.0.1/").unwrap();

        // Reject single-label TLD Domain and IP Domain attributes.
        jar.store_from_headers(&https, &["bad=1; Domain=com".to_string()], 1_000);
        jar.store_from_headers(&ip, &["ipbad=1; Domain=0.1".to_string()], 1_000);
        assert_eq!(jar.len(1_000), 0);

        // Reject Secure / __Host- / __Secure- from plain HTTP.
        jar.store_from_headers(
            &http,
            &[
                "sec=1; Secure".to_string(),
                "__Host-a=1; Secure; Path=/".to_string(),
            ],
            1_000,
        );
        assert_eq!(jar.len(1_000), 0);

        // Parse RFC 1123 Expires and delete on past Expires.
        jar.store_from_headers(
            &https,
            &["exp=yes; Path=/; Expires=Wed, 01 Jan 2025 00:00:00 GMT".to_string()],
            1_700_000_000,
        );
        assert!(jar.cookie_header_for_url(&https, 1_700_000_000).is_some());
        assert!(jar.cookie_header_for_url(&https, 1_800_000_000).is_none());
    }

    #[test]
    fn supports_openapi31_type_arrays_examples_and_nullable_combinators() {
        let schema = json!({
            "type": ["string", "null"],
            "examples": ["hello"]
        });
        let lines = schema_lines("value", &schema, &[]);
        assert!(lines.iter().any(|l| l.contains("string | null")));
        let example = media_type_example(&json!({"schema": schema}), &[]);
        assert_eq!(example, Some(json!("hello")));

        let spec = json!({
            "paths": {
                "/item": {
                    "get": {
                        "responses": {
                            "200": {
                                "description": "ok",
                                "content": {
                                    "application/json": {
                                        "schema": {
                                            "nullable": true,
                                            "oneOf": [{"type": "string"}, {"type": "integer"}]
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        });
        let op = operations(&spec).remove(0);
        let report = super::validate_response_against_operation(
            &op,
            &[],
            "200",
            &[("content-type".to_string(), "application/json".to_string())],
            "null",
        );
        assert!(report.issues.is_empty(), "{:?}", report.issues);
    }

    #[test]
    fn redacts_form_urlencoded_bodies_in_all_snippets() {
        let req = super::BuiltRequest {
            method: reqwest::Method::POST,
            url: url::Url::parse("https://api.example.com/oauth/token").unwrap(),
            safe_url: "https://api.example.com/oauth/token".to_string(),
            headers: vec![(
                reqwest::header::CONTENT_TYPE,
                reqwest::header::HeaderValue::from_static("application/x-www-form-urlencoded"),
            )],
            body: Some("grant_type=client_credentials&client_secret=super-secret".to_string()),
            raw_body_bytes: None,
            multipart_fields: Vec::new(),
        };
        let snippets = request_snippets(&req);
        for (lang, code) in &snippets {
            assert!(
                code.contains("grant_type=client_credentials"),
                "{lang} omitted form body: {code}"
            );
            assert!(
                !code.contains("super-secret"),
                "{lang} leaked client_secret: {code}"
            );
        }
    }
}
