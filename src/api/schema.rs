//! Recursive schema tree rendering, schema reference collection, and media-type example generation.

use serde_json::Value;

use super::model::Operation;

pub fn schema_lines(name: &str, schema: &Value, schemas: &[(String, Value)]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut visited = vec![name.to_string()];
    render_schema(name, schema, 0, schemas, &mut visited, &mut lines);
    lines
}

pub fn operation_schema_references(operation: &Operation) -> Vec<String> {
    let mut references = Vec::new();
    for parameter in &operation.parameters {
        collect_schema_references(&parameter.schema, &mut references);
    }
    if let Some(request_body) = &operation.request_body {
        collect_schema_references(request_body, &mut references);
    }
    for response in &operation.responses {
        for (_, content) in &response.content {
            collect_schema_references(content, &mut references);
        }
    }
    references.sort();
    references.dedup();
    references
}

fn collect_schema_references(value: &Value, references: &mut Vec<String>) {
    match value {
        Value::Object(object) => {
            if let Some(reference) = object.get("$ref").and_then(Value::as_str)
                && let Some(name) = reference.strip_prefix("#/components/schemas/")
            {
                references.push(name.replace("~1", "/").replace("~0", "~"));
            }
            for value in object.values() {
                collect_schema_references(value, references);
            }
        }
        Value::Array(values) => {
            for value in values {
                collect_schema_references(value, references);
            }
        }
        _ => {}
    }
}

fn render_schema(
    name: &str,
    schema: &Value,
    depth: usize,
    schemas: &[(String, Value)],
    visited: &mut Vec<String>,
    lines: &mut Vec<String>,
) {
    if lines.len() >= 250 {
        return;
    }
    let indent = "  ".repeat(depth.min(12));
    let reference = schema.get("$ref").and_then(Value::as_str);
    let mut details = match schema.get("type") {
        Some(Value::String(name)) => name.clone(),
        Some(Value::Array(items)) => {
            let joined = items
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" | ");
            if joined.is_empty() {
                "object".to_string()
            } else {
                joined
            }
        }
        _ => "object".to_string(),
    };
    if let Some(format) = schema.get("format").and_then(Value::as_str) {
        details.push_str(&format!(" ({format})"));
    }
    if let Some(values) = schema.get("enum").and_then(Value::as_array) {
        details.push_str(&format!(
            " enum [{}]",
            values
                .iter()
                .map(value_label)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if let Some(default) = schema.get("default") {
        details.push_str(&format!(" default {}", value_label(default)));
    }
    lines.push(format!("{indent}{name}: {details}"));
    if let Some(reference) = reference {
        lines.push(format!("{indent}  → {reference}"));
        let target = reference
            .strip_prefix("#/components/schemas/")
            .map(|name| name.replace("~1", "/").replace("~0", "~"));
        let Some(target) = target else {
            return;
        };
        if visited.contains(&target) {
            lines.push(format!("{indent}  (cycle omitted)"));
            return;
        }
        let Some((_, target_schema)) = schemas
            .iter()
            .find(|(schema_name, _)| schema_name == &target)
        else {
            return;
        };
        if depth >= 8 {
            lines.push(format!("{indent}  (depth limit)"));
            return;
        }
        visited.push(target.clone());
        render_schema(&target, target_schema, depth + 1, schemas, visited, lines);
        visited.pop();
        return;
    }
    if depth >= 8 {
        lines.push(format!("{indent}  (depth limit)"));
        return;
    }
    let required = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).collect::<Vec<_>>())
        .unwrap_or_default();
    if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
        for (property, value) in properties {
            let marker = if required.contains(&property.as_str()) {
                " *"
            } else {
                ""
            };
            render_schema(
                &format!("{property}{marker}"),
                value,
                depth + 1,
                schemas,
                visited,
                lines,
            );
        }
    }
    if let Some(items) = schema.get("items") {
        render_schema("items", items, depth + 1, schemas, visited, lines);
    }
    for composition in ["allOf", "oneOf", "anyOf"] {
        if let Some(compositions) = schema.get(composition).and_then(Value::as_array) {
            for (index, child) in compositions.iter().enumerate() {
                render_schema(
                    &format!("{composition}[{index}]"),
                    child,
                    depth + 1,
                    schemas,
                    visited,
                    lines,
                );
            }
        }
    }
}

pub fn media_type_example(media: &Value, schemas: &[(String, Value)]) -> Option<Value> {
    if let Some(example) = media.get("example") {
        return Some(example.clone());
    }
    if let Some(examples) = media.get("examples").and_then(Value::as_object)
        && let Some(value) = examples.values().find_map(|example| example.get("value"))
    {
        return Some(value.clone());
    }
    example_from_schema(media.get("schema")?, schemas, &mut Vec::new(), 0)
}

fn example_from_schema(
    schema: &Value,
    schemas: &[(String, Value)],
    visited: &mut Vec<String>,
    depth: usize,
) -> Option<Value> {
    if depth >= 8 {
        return None;
    }
    if let Some(example) = schema.get("example") {
        return Some(example.clone());
    }
    if let Some(example) = schema
        .get("examples")
        .and_then(Value::as_array)
        .and_then(|examples| examples.first())
    {
        return Some(example.clone());
    }
    if let Some(value) = schema.get("default") {
        return Some(value.clone());
    }
    if let Some(value) = schema.get("const") {
        return Some(value.clone());
    }
    if let Some(value) = schema
        .get("enum")
        .and_then(Value::as_array)
        .and_then(|values| values.first())
    {
        return Some(value.clone());
    }
    if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
        let target = reference
            .strip_prefix("#/components/schemas/")?
            .replace("~1", "/")
            .replace("~0", "~");
        if visited.contains(&target) {
            return None;
        }
        let (_, target_schema) = schemas.iter().find(|(name, _)| name == &target)?;
        visited.push(target);
        let value = example_from_schema(target_schema, schemas, visited, depth + 1);
        visited.pop();
        return value;
    }
    if let Some(compositions) = schema.get("allOf").and_then(Value::as_array) {
        let mut object = serde_json::Map::new();
        for child in compositions {
            if let Some(Value::Object(properties)) =
                example_from_schema(child, schemas, visited, depth + 1)
            {
                object.extend(properties);
            }
        }
        if !object.is_empty() {
            return Some(Value::Object(object));
        }
        return compositions
            .first()
            .and_then(|child| example_from_schema(child, schemas, visited, depth + 1));
    }
    for composition in ["oneOf", "anyOf"] {
        if let Some(compositions) = schema.get(composition).and_then(Value::as_array)
            && let Some(value) = compositions
                .iter()
                .find_map(|child| example_from_schema(child, schemas, visited, depth + 1))
        {
            return Some(value);
        }
    }
    if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
        let mut object = serde_json::Map::new();
        for (name, property) in properties {
            if property.get("readOnly").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let value =
                example_from_schema(property, schemas, visited, depth + 1).unwrap_or(Value::Null);
            object.insert(name.clone(), value);
        }
        return Some(Value::Object(object));
    }
    let primary_type = match schema.get("type") {
        Some(Value::String(name)) => name.as_str(),
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .find(|name| *name != "null")
            .or_else(|| items.iter().filter_map(Value::as_str).next())
            .unwrap_or("string"),
        _ => "string",
    };
    match primary_type {
        "object" => Some(Value::Object(serde_json::Map::new())),
        "array" => {
            let item = schema
                .get("items")
                .and_then(|items| example_from_schema(items, schemas, visited, depth + 1));
            Some(Value::Array(item.into_iter().collect()))
        }
        "integer" | "number" => Some(Value::from(0)),
        "boolean" => Some(Value::Bool(false)),
        "null" => Some(Value::Null),
        _ => Some(Value::String("string".to_string())),
    }
}

pub fn format_example_for_media_type(
    media_type: &str,
    value: &Value,
    schema: Option<&Value>,
) -> String {
    let media_type = media_type.to_ascii_lowercase();
    if media_type.contains("xml") {
        let root = xml_root_name(schema);
        let mut output = String::new();
        write_xml_value(&root, value, 0, &mut output);
        output
    } else if media_type.contains("x-www-form-urlencoded") {
        match value {
            Value::Object(object) => {
                let mut serializer = url::form_urlencoded::Serializer::new(String::new());
                for (name, value) in object {
                    match value {
                        Value::Array(values) => {
                            for value in values {
                                serializer.append_pair(name, &example_scalar_text(value));
                            }
                        }
                        _ => {
                            serializer.append_pair(name, &example_scalar_text(value));
                        }
                    }
                }
                serializer.finish()
            }
            _ => example_scalar_text(value),
        }
    } else if media_type.starts_with("text/") || media_type.contains("octet-stream") {
        value.as_str().map(str::to_string).unwrap_or_else(|| {
            serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
        })
    } else {
        serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
    }
}

fn xml_root_name(schema: Option<&Value>) -> String {
    let Some(schema) = schema else {
        return "request".to_string();
    };
    if let Some(name) = schema
        .get("xml")
        .and_then(|xml| xml.get("name"))
        .and_then(Value::as_str)
    {
        return name.to_string();
    }
    schema
        .get("$ref")
        .and_then(Value::as_str)
        .and_then(|reference| reference.rsplit('/').next())
        .map(|name| name.replace("~1", "/").replace("~0", "~"))
        .unwrap_or_else(|| "request".to_string())
}

fn write_xml_value(name: &str, value: &Value, depth: usize, output: &mut String) {
    let indent = "  ".repeat(depth.min(12));
    match value {
        Value::Object(object) if !object.is_empty() => {
            output.push_str(&format!("{indent}<{name}>"));
            for (key, value) in object {
                output.push('\n');
                write_xml_value(key, value, depth + 1, output);
            }
            output.push_str(&format!("\n{indent}</{name}>"));
        }
        Value::Array(values) if !values.is_empty() => {
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    output.push('\n');
                }
                write_xml_value(name, value, depth, output);
            }
        }
        Value::Object(_) | Value::Array(_) | Value::Null => {
            output.push_str(&format!("{indent}<{name}/>"));
        }
        Value::String(text) => {
            output.push_str(&format!("{indent}<{name}>{}</{name}>", escape_xml(text)));
        }
        other => {
            output.push_str(&format!("{indent}<{name}>{other}</{name}>"));
        }
    }
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn example_scalar_text(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| value.to_string())
}

fn value_label(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| value.to_string())
}
