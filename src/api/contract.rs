//! Response contract validation against OpenAPI 3.0 / 3.1 operation schemas.

use serde_json::Value;

use super::model::Operation;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractIssue {
    pub path: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResponseContractReport {
    pub matched_status: Option<String>,
    pub matched_content_type: Option<String>,
    pub issues: Vec<ContractIssue>,
}


/// Validate an actual HTTP response against an OpenAPI operation's documented
/// status codes, content types, and response JSON schema.
pub fn validate_response_against_operation(
    operation: &Operation,
    schemas: &[(String, Value)],
    status_code: &str,
    response_headers: &[(String, String)],
    response_body: &str,
) -> ResponseContractReport {
    let mut report = ResponseContractReport::default();
    if operation.responses.is_empty() {
        return report;
    }

    let wildcard_class = status_code
        .chars()
        .next()
        .map(|digit| format!("{digit}XX"));

    let matched = operation
        .responses
        .iter()
        .find(|r| r.status == status_code)
        .or_else(|| {
            wildcard_class.as_deref().and_then(|class| {
                operation
                    .responses
                    .iter()
                    .find(|r| r.status.eq_ignore_ascii_case(class))
            })
        })
        .or_else(|| {
            operation
                .responses
                .iter()
                .find(|r| r.status.eq_ignore_ascii_case("default"))
        });

    let Some(spec_response) = matched else {
        let documented = operation
            .responses
            .iter()
            .map(|r| r.status.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        report.issues.push(ContractIssue {
            path: "status".to_string(),
            message: format!(
                "Status {status_code} is not documented (expected one of: {documented})"
            ),
        });
        return report;
    };
    report.matched_status = Some(spec_response.status.clone());

    if spec_response.content.is_empty() {
        return report;
    }

    let actual_ct = response_headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .map(|(_, value)| {
            value
                .split(';')
                .next()
                .unwrap_or(value)
                .trim()
                .to_ascii_lowercase()
        });

    let matched_media = actual_ct
        .as_deref()
        .and_then(|ct| {
            spec_response
                .content
                .iter()
                .find(|(media, _)| media_type_matches(media, ct))
        })
        .or_else(|| {
            if actual_ct.is_none() {
                spec_response.content.first()
            } else {
                None
            }
        });

    let Some((media_name, media_obj)) = matched_media else {
        let expected = spec_response
            .content
            .iter()
            .map(|(m, _)| m.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        report.issues.push(ContractIssue {
            path: "header.content-type".to_string(),
            message: format!(
                "Content-Type `{}` does not match documented media types ({expected})",
                actual_ct.unwrap_or_else(|| "<missing>".to_string())
            ),
        });
        return report;
    };
    report.matched_content_type = Some(media_name.clone());

    let is_json_media = media_name.to_ascii_lowercase().contains("json")
        || actual_ct
            .as_deref()
            .is_some_and(|ct| ct.contains("json"));
    if is_json_media && let Some(schema) = media_obj.get("schema") {
        let trimmed = response_body.trim();
        if trimmed.is_empty() {
            report.issues.push(ContractIssue {
                path: "$".to_string(),
                message: "Expected a JSON response body matching schema, but body was empty"
                    .to_string(),
            });
        } else {
            match serde_json::from_str::<Value>(trimmed) {
                Ok(json_body) => {
                    validate_value_against_schema(
                        &json_body,
                        schema,
                        schemas,
                        "$",
                        &mut Vec::new(),
                        &mut report.issues,
                        0,
                    );
                }
                Err(error) => {
                    report.issues.push(ContractIssue {
                        path: "$".to_string(),
                        message: format!("Response body is not valid JSON: {error}"),
                    });
                }
            }
        }
    }

    report
}

fn media_type_matches(documented: &str, actual: &str) -> bool {
    let doc = documented
        .split(';')
        .next()
        .unwrap_or(documented)
        .trim()
        .to_ascii_lowercase();
    if doc == "*/*" || doc == actual {
        return true;
    }
    if let Some((doc_type, "*")) = doc.split_once('/')
        && let Some((act_type, _)) = actual.split_once('/')
    {
        return doc_type == act_type;
    }
    false
}

fn validate_value_against_schema(
    value: &Value,
    schema: &Value,
    schemas: &[(String, Value)],
    path: &str,
    visited_refs: &mut Vec<String>,
    issues: &mut Vec<ContractIssue>,
    depth: usize,
) {
    if depth >= 12 || issues.len() >= 50 {
        return;
    }
    if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
        if let Some(target_name) = reference
            .strip_prefix("#/components/schemas/")
            .map(|name| name.replace("~1", "/").replace("~0", "~"))
        {
            if visited_refs.contains(&target_name) {
                return;
            }
            if let Some((_, target_schema)) = schemas.iter().find(|(n, _)| n == &target_name) {
                visited_refs.push(target_name);
                validate_value_against_schema(
                    value,
                    target_schema,
                    schemas,
                    path,
                    visited_refs,
                    issues,
                    depth + 1,
                );
                visited_refs.pop();
            }
        }
        return;
    }

    if let Some(all_of) = schema.get("allOf").and_then(Value::as_array) {
        for sub in all_of {
            validate_value_against_schema(
                value,
                sub,
                schemas,
                path,
                visited_refs,
                issues,
                depth + 1,
            );
        }
    }
    for comb in ["oneOf", "anyOf"] {
        if let Some(branches) = schema.get(comb).and_then(Value::as_array)
            && !branches.is_empty()
        {
            let mut matched_count = 0usize;
            for branch in branches {
                let mut probe = Vec::new();
                validate_value_against_schema(
                    value,
                    branch,
                    schemas,
                    path,
                    visited_refs,
                    &mut probe,
                    depth + 1,
                );
                if probe.is_empty() {
                    matched_count += 1;
                }
            }
            if comb == "anyOf" && matched_count == 0 {
                issues.push(ContractIssue {
                    path: path.to_string(),
                    message: "Value did not match any `anyOf` schema branch".to_string(),
                });
            } else if comb == "oneOf" && matched_count != 1 {
                issues.push(ContractIssue {
                    path: path.to_string(),
                    message: format!(
                        "Value matched {matched_count} `oneOf` branches (expected exactly 1)"
                    ),
                });
            }
        }
    }

    let nullable = schema
        .get("nullable")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if value.is_null() && nullable {
        return;
    }

    if let Some(expected_const) = schema.get("const")
        && value != expected_const
    {
        issues.push(ContractIssue {
            path: path.to_string(),
            message: format!("Expected constant value {expected_const}, got {value}"),
        });
    }

    if let Some(enum_vals) = schema.get("enum").and_then(Value::as_array)
        && !enum_vals.iter().any(|allowed| allowed == value)
    {
        issues.push(ContractIssue {
            path: path.to_string(),
            message: format!("Value {value} is not in allowed enum {enum_vals:?}"),
        });
    }

    if let Some(schema_type) = schema.get("type") {
        let allowed_types: Vec<&str> = match schema_type {
            Value::String(s) => vec![s.as_str()],
            Value::Array(arr) => arr.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        if !allowed_types.is_empty() && !allowed_types.iter().any(|t| value_matches_type(value, t))
        {
            issues.push(ContractIssue {
                path: path.to_string(),
                message: format!(
                    "Expected type `{}`, got `{}`",
                    allowed_types.join(" | "),
                    json_value_type_name(value)
                ),
            });
            return;
        }
    }

    match value {
        Value::Object(obj) => {
            if let Some(required) = schema.get("required").and_then(Value::as_array) {
                for req in required.iter().filter_map(Value::as_str) {
                    if !obj.contains_key(req) {
                        issues.push(ContractIssue {
                            path: format!("{path}.{req}"),
                            message: format!("Missing required property `{req}`"),
                        });
                    }
                }
            }
            let props = schema.get("properties").and_then(Value::as_object);
            let additional = schema.get("additionalProperties");
            for (key, prop_val) in obj {
                let child_path = format!("{path}.{key}");
                if let Some(prop_schema) = props.and_then(|p| p.get(key)) {
                    validate_value_against_schema(
                        prop_val,
                        prop_schema,
                        schemas,
                        &child_path,
                        visited_refs,
                        issues,
                        depth + 1,
                    );
                } else if let Some(add) = additional {
                    if add.as_bool() == Some(false) {
                        issues.push(ContractIssue {
                            path: child_path,
                            message: format!("Unexpected additional property `{key}`"),
                        });
                    } else if add.is_object() {
                        validate_value_against_schema(
                            prop_val,
                            add,
                            schemas,
                            &child_path,
                            visited_refs,
                            issues,
                            depth + 1,
                        );
                    }
                }
            }
        }
        Value::Array(items) => {
            if let Some(min_items) = schema.get("minItems").and_then(Value::as_u64)
                && (items.len() as u64) < min_items
            {
                issues.push(ContractIssue {
                    path: path.to_string(),
                    message: format!("Array has {} items (minItems: {min_items})", items.len()),
                });
            }
            if let Some(max_items) = schema.get("maxItems").and_then(Value::as_u64)
                && (items.len() as u64) > max_items
            {
                issues.push(ContractIssue {
                    path: path.to_string(),
                    message: format!("Array has {} items (maxItems: {max_items})", items.len()),
                });
            }
            if let Some(item_schema) = schema.get("items") {
                for (idx, item) in items.iter().take(25).enumerate() {
                    validate_value_against_schema(
                        item,
                        item_schema,
                        schemas,
                        &format!("{path}[{idx}]"),
                        visited_refs,
                        issues,
                        depth + 1,
                    );
                }
            }
        }
        Value::String(s) => {
            let char_len = s.chars().count() as u64;
            if let Some(min_len) = schema.get("minLength").and_then(Value::as_u64)
                && char_len < min_len
            {
                issues.push(ContractIssue {
                    path: path.to_string(),
                    message: format!("String length {char_len} is less than minLength {min_len}"),
                });
            }
            if let Some(max_len) = schema.get("maxLength").and_then(Value::as_u64)
                && char_len > max_len
            {
                issues.push(ContractIssue {
                    path: path.to_string(),
                    message: format!("String length {char_len} exceeds maxLength {max_len}"),
                });
            }
        }
        Value::Number(n) => {
            if let Some(num) = n.as_f64() {
                if let Some(min) = schema.get("minimum").and_then(Value::as_f64)
                    && num < min
                {
                    issues.push(ContractIssue {
                        path: path.to_string(),
                        message: format!("Value {num} is less than minimum {min}"),
                    });
                }
                if let Some(max) = schema.get("maximum").and_then(Value::as_f64)
                    && num > max
                {
                    issues.push(ContractIssue {
                        path: path.to_string(),
                        message: format!("Value {num} exceeds maximum {max}"),
                    });
                }
            }
        }
        _ => {}
    }
}

fn value_matches_type(value: &Value, expected: &str) -> bool {
    match expected {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        "integer" => value.is_i64() || value.is_u64(),
        "number" => value.is_number(),
        _ => true,
    }
}

fn json_value_type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(n) if n.is_i64() || n.is_u64() => "integer",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

