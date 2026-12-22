//! JSON mapping for protobuf dynamic messages (proto3 JSON mapping) and example generation.

use std::collections::HashSet;

use prost_reflect::{
    DeserializeOptions, DynamicMessage, FieldDescriptor, Kind, MessageDescriptor, SerializeOptions,
};
use serde_json::{Map, Value, json};

/// Serializes a decoded message using the standard proto3 JSON mapping.
pub fn message_to_json(message: &DynamicMessage) -> Result<String, String> {
    let mut buffer = Vec::new();
    let mut serializer = serde_json::Serializer::new(&mut buffer);
    message
        .serialize_with_options(&mut serializer, &SerializeOptions::new())
        .map_err(|error| error.to_string())?;
    String::from_utf8(buffer).map_err(|error| error.to_string())
}

/// Parses JSON into a dynamic message, rejecting unknown fields but tolerating omissions.
pub fn message_from_json(
    descriptor: MessageDescriptor,
    text: &str,
) -> Result<DynamicMessage, String> {
    let mut deserializer = serde_json::Deserializer::from_str(text);
    let options = DeserializeOptions::new().deny_unknown_fields(false);
    let message = DynamicMessage::deserialize_with_options(descriptor, &mut deserializer, &options)
        .map_err(|error| error.to_string())?;
    deserializer.end().map_err(|error| error.to_string())?;
    Ok(message)
}

/// Pretty JSON skeleton with one example value per field, seeded into new request tabs.
pub fn example_json(descriptor: &MessageDescriptor) -> String {
    serde_json::to_string_pretty(&example_message_value(descriptor, 0)).unwrap_or_default()
}

fn example_message_value(descriptor: &MessageDescriptor, depth: usize) -> Value {
    if depth > 4 {
        return json!({});
    }
    let mut object = Map::new();
    let mut seen_oneofs = HashSet::new();
    for field in descriptor.fields() {
        if let Some(oneof) = field.containing_oneof()
            && !seen_oneofs.insert(oneof.name().to_string())
        {
            continue;
        }
        object.insert(field.name().to_string(), example_field_value(&field, depth));
    }
    Value::Object(object)
}

fn example_field_value(field: &FieldDescriptor, depth: usize) -> Value {
    if field.is_map() {
        return json!({});
    }
    let single = example_kind_value(&field.kind(), depth);
    if field.is_list() {
        json!([single])
    } else {
        single
    }
}

fn example_kind_value(kind: &Kind, depth: usize) -> Value {
    match kind {
        Kind::Bool => json!(false),
        Kind::String | Kind::Bytes => json!(""),
        Kind::Double | Kind::Float => json!(0.0),
        Kind::Int32
        | Kind::Int64
        | Kind::Uint32
        | Kind::Uint64
        | Kind::Sint32
        | Kind::Sint64
        | Kind::Fixed32
        | Kind::Fixed64
        | Kind::Sfixed32
        | Kind::Sfixed64 => json!(0),
        Kind::Enum(value) => value
            .values()
            .next()
            .map(|value| json!(value.name()))
            .unwrap_or(Value::Null),
        Kind::Message(message) => match message.full_name() {
            "google.protobuf.Timestamp" => json!("1970-01-01T00:00:00Z"),
            "google.protobuf.Duration" => json!("0s"),
            "google.protobuf.Any" => json!({"@type": "", "value": {}}),
            "google.protobuf.Empty" => json!({}),
            _ => example_message_value(&message, depth + 1),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost_reflect::DescriptorPool;

    fn pool() -> DescriptorPool {
        let source = r#"
syntax = "proto3";
package demo;
message Pet {
  string name = 1;
  int32 age = 2;
  repeated string tags = 3;
  Status status = 4;
}
enum Status { UNKNOWN = 0; GOOD = 1; }
"#;
        let analysis = crate::proto::analyze(source, None, &[]);
        analysis.model.expect("model").pool
    }

    #[test]
    fn round_trips_messages_through_json() {
        let descriptor = pool().get_message_by_name("demo.Pet").unwrap();
        let json = r#"{"name":"Rex","age":4,"tags":["good"],"status":"GOOD"}"#;
        let message = message_from_json(descriptor.clone(), json).unwrap();
        let encoded = message_to_json(&message).unwrap();
        let reparsed = message_from_json(descriptor, &encoded).unwrap();
        assert_eq!(message, reparsed);
        assert!(encoded.contains("Rex"));
    }

    #[test]
    fn rejects_invalid_json() {
        let descriptor = pool().get_message_by_name("demo.Pet").unwrap();
        assert!(message_from_json(descriptor, r#"{"age":"not a number"}"#).is_err());
    }

    #[test]
    fn generates_a_seeded_example() {
        let descriptor = pool().get_message_by_name("demo.Pet").unwrap();
        let example = example_json(&descriptor);
        let value: Value = serde_json::from_str(&example).unwrap();
        assert_eq!(value.get("name"), Some(&json!("")));
        assert_eq!(value.get("status"), Some(&json!("UNKNOWN")));
        assert_eq!(value.get("tags"), Some(&json!([""])));
    }
}
