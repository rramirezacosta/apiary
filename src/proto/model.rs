//! Descriptor-backed model of a compiled `.proto` document.
//!
//! The raw `FileDescriptorSet` is kept in a [`DescriptorPool`] for dynamic message handling,
//! while services, messages and enums are flattened into plain structs the preview can render.

use std::collections::HashMap;

use prost_reflect::{DescriptorPool, Kind, MessageDescriptor};
use prost_types::{
    DescriptorProto, EnumDescriptorProto, FieldDescriptorProto, FileDescriptorProto,
    FileDescriptorSet, field_descriptor_proto::Label,
};

// The model is consumed incrementally by the preview and request tabs; keep the full
// descriptor-derived shape available rather than trimming fields to today's readers.
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct ProtoModel {
    pub file_name: String,
    pub package: String,
    pub syntax: String,
    pub services: Vec<ProtoService>,
    pub messages: Vec<ProtoMessage>,
    pub enums: Vec<ProtoEnum>,
    /// Zero-based (line, column) of each declaration, keyed by full name
    /// (`demo.Greeter`, `demo.Greeter/SayHello`, `demo.HelloRequest`, …).
    pub locations: HashMap<String, (usize, usize)>,
    /// All message/enum descriptors from the document and its imports.
    pub pool: DescriptorPool,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct ProtoService {
    pub name: String,
    pub full_name: String,
    pub description: String,
    pub methods: Vec<ProtoMethod>,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct ProtoMethod {
    pub name: String,
    /// The canonical gRPC method path, e.g. `demo.v1.Greeter/SayHello`.
    pub full_name: String,
    pub input_type: String,
    pub output_type: String,
    pub client_streaming: bool,
    pub server_streaming: bool,
    pub description: String,
}

impl ProtoMethod {
    pub fn streaming_label(&self) -> &'static str {
        match (self.client_streaming, self.server_streaming) {
            (false, false) => "unary",
            (false, true) => "server streaming",
            (true, false) => "client streaming",
            (true, true) => "bidirectional streaming",
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct ProtoMessage {
    pub name: String,
    pub full_name: String,
    pub description: String,
    pub fields: Vec<ProtoField>,
    pub nested: Vec<ProtoMessage>,
    pub enums: Vec<ProtoEnum>,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct ProtoField {
    pub name: String,
    pub number: i32,
    pub type_label: String,
    pub description: String,
    pub optional: bool,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct ProtoEnum {
    pub name: String,
    pub full_name: String,
    pub description: String,
    pub values: Vec<(String, i32)>,
}

impl ProtoModel {
    /// Builds the model from a compiled descriptor set, reading comments from `primary_file`.
    pub fn from_file_descriptor_set(
        descriptor_set: &FileDescriptorSet,
        primary_file: &str,
    ) -> Option<Self> {
        let pool = DescriptorPool::from_file_descriptor_set(descriptor_set.clone()).ok()?;
        let file = descriptor_set
            .file
            .iter()
            .find(|file| file.name.as_deref() == Some(primary_file))
            .or_else(|| descriptor_set.file.last())?;
        let comments = comment_map(file);
        let spans = span_map(file);
        let mut locations = HashMap::new();
        let package = file.package.clone().unwrap_or_default();

        let services = file
            .service
            .iter()
            .enumerate()
            .map(|(index, service)| {
                let path = vec![6, index as i32];
                let name = service.name.clone().unwrap_or_default();
                let full_name = qualify(&package, &name);
                if let Some(position) = spans.get(&path) {
                    locations.insert(full_name.clone(), *position);
                }
                let methods = service
                    .method
                    .iter()
                    .enumerate()
                    .map(|(method_index, method)| {
                        let mut method_path = path.clone();
                        method_path.extend([2, method_index as i32]);
                        let method_name = method.name.clone().unwrap_or_default();
                        let method_full_name = format!("{full_name}/{method_name}");
                        if let Some(position) = spans.get(&method_path) {
                            locations.insert(method_full_name.clone(), *position);
                        }
                        ProtoMethod {
                            full_name: method_full_name,
                            input_type: method
                                .input_type
                                .as_deref()
                                .unwrap_or_default()
                                .trim_start_matches('.')
                                .to_string(),
                            output_type: method
                                .output_type
                                .as_deref()
                                .unwrap_or_default()
                                .trim_start_matches('.')
                                .to_string(),
                            client_streaming: method.client_streaming.unwrap_or(false),
                            server_streaming: method.server_streaming.unwrap_or(false),
                            description: comment(&comments, &method_path),
                            name: method_name,
                        }
                    })
                    .collect();
                ProtoService {
                    full_name,
                    description: comment(&comments, &path),
                    methods,
                    name,
                }
            })
            .collect();

        let messages = file
            .message_type
            .iter()
            .enumerate()
            .map(|(index, message)| {
                collect_message(
                    message,
                    &package,
                    vec![4, index as i32],
                    &comments,
                    &spans,
                    &mut locations,
                    &pool,
                )
            })
            .collect();

        let enums = file
            .enum_type
            .iter()
            .enumerate()
            .map(|(index, value)| {
                collect_enum(
                    value,
                    &package,
                    vec![5, index as i32],
                    &comments,
                    &spans,
                    &mut locations,
                )
            })
            .collect();

        Some(Self {
            file_name: primary_file.to_string(),
            package,
            syntax: file.syntax.clone().unwrap_or_else(|| "proto2".to_string()),
            services,
            messages,
            enums,
            locations,
            pool,
        })
    }

    /// Builds a model from descriptors discovered through server reflection.
    pub fn from_reflected_pool(pool: DescriptorPool, target: &str) -> Self {
        let services = pool
            .services()
            .map(|service| ProtoService {
                name: service.name().to_string(),
                full_name: service.full_name().to_string(),
                description: String::new(),
                methods: service
                    .methods()
                    .map(|method| ProtoMethod {
                        full_name: format!("{}/{}", service.full_name(), method.name()),
                        input_type: method.input().full_name().to_string(),
                        output_type: method.output().full_name().to_string(),
                        client_streaming: method.is_client_streaming(),
                        server_streaming: method.is_server_streaming(),
                        description: String::new(),
                        name: method.name().to_string(),
                    })
                    .collect(),
            })
            .collect();
        let messages = pool
            .all_messages()
            .filter(|message| !message.is_map_entry())
            .map(|message| ProtoMessage {
                name: message.name().to_string(),
                full_name: message.full_name().to_string(),
                description: String::new(),
                fields: message.fields().map(field_from_descriptor).collect(),
                nested: Vec::new(),
                enums: Vec::new(),
            })
            .collect();
        let enums = pool
            .all_enums()
            .map(|value| ProtoEnum {
                name: value.name().to_string(),
                full_name: value.full_name().to_string(),
                description: String::new(),
                values: value
                    .values()
                    .map(|value| (value.name().to_string(), value.number()))
                    .collect(),
            })
            .collect();
        Self {
            file_name: target.to_string(),
            package: String::new(),
            syntax: "proto3".to_string(),
            services,
            messages,
            enums,
            locations: HashMap::new(),
            pool,
        }
    }

    pub fn message(&self, full_name: &str) -> Option<MessageDescriptor> {
        self.pool.get_message_by_name(full_name)
    }

    /// OpenAPI-style schema value for a message, so the preview's schema tree can render it.
    pub fn message_schema(&self, message: &MessageDescriptor) -> serde_json::Value {
        message_schema_value(message, 0)
    }

    pub fn all_messages<'a>(&'a self) -> Box<dyn Iterator<Item = &'a ProtoMessage> + 'a> {
        Box::new(
            self.messages
                .iter()
                .flat_map(|message| std::iter::once(message).chain(descendants(message))),
        )
    }
}

fn descendants(message: &ProtoMessage) -> Box<dyn Iterator<Item = &ProtoMessage> + '_> {
    Box::new(
        message
            .nested
            .iter()
            .flat_map(|nested| std::iter::once(nested).chain(descendants(nested))),
    )
}

fn field_from_descriptor(field: prost_reflect::FieldDescriptor) -> ProtoField {
    let base = kind_label(&field.kind());
    let type_label = if field.is_map() {
        match field.kind() {
            Kind::Message(entry) => format!(
                "map<{}, {}>",
                kind_label(&entry.map_entry_key_field().kind()),
                kind_label(&entry.map_entry_value_field().kind())
            ),
            _ => base,
        }
    } else if field.is_list() {
        format!("repeated {base}")
    } else if field.supports_presence() {
        format!("optional {base}")
    } else {
        base
    };
    ProtoField {
        name: field.name().to_string(),
        number: field.number() as i32,
        type_label,
        description: String::new(),
        optional: field.supports_presence(),
    }
}

fn qualify(package: &str, name: &str) -> String {
    if package.is_empty() {
        name.to_string()
    } else {
        format!("{package}.{name}")
    }
}

fn comment_map(file: &FileDescriptorProto) -> HashMap<Vec<i32>, String> {
    let mut map = HashMap::new();
    if let Some(info) = &file.source_code_info {
        for location in &info.location {
            let text = location
                .leading_comments
                .as_deref()
                .unwrap_or_default()
                .trim();
            if !text.is_empty() {
                map.insert(location.path.clone(), text.to_string());
            }
        }
    }
    map
}

fn comment(map: &HashMap<Vec<i32>, String>, path: &[i32]) -> String {
    map.get(path).cloned().unwrap_or_default()
}

/// Zero-based (line, column) of each declaration path in the source.
fn span_map(file: &FileDescriptorProto) -> HashMap<Vec<i32>, (usize, usize)> {
    let mut map = HashMap::new();
    if let Some(info) = &file.source_code_info {
        for location in &info.location {
            if let Some(line) = location.span.first() {
                map.insert(
                    location.path.clone(),
                    (
                        *line as usize,
                        location.span.get(1).copied().unwrap_or(0) as usize,
                    ),
                );
            }
        }
    }
    map
}

#[allow(clippy::too_many_arguments)]
fn collect_message(
    message: &DescriptorProto,
    parent: &str,
    path: Vec<i32>,
    comments: &HashMap<Vec<i32>, String>,
    spans: &HashMap<Vec<i32>, (usize, usize)>,
    locations: &mut HashMap<String, (usize, usize)>,
    pool: &DescriptorPool,
) -> ProtoMessage {
    let name = message.name.clone().unwrap_or_default();
    let full_name = qualify(parent, &name);
    if let Some(position) = spans.get(&path) {
        locations.insert(full_name.clone(), *position);
    }
    let fields = message
        .field
        .iter()
        .enumerate()
        .map(|(index, field)| {
            let mut field_path = path.clone();
            field_path.extend([2, index as i32]);
            ProtoField {
                name: field.name.clone().unwrap_or_default(),
                number: field.number.unwrap_or_default(),
                type_label: field_type_label(field, pool),
                description: comment(comments, &field_path),
                optional: field.label() == Label::Optional
                    && field.proto3_optional.unwrap_or(false),
            }
        })
        .collect();
    let nested = message
        .nested_type
        .iter()
        .enumerate()
        .filter(|(_, nested)| {
            !nested
                .options
                .as_ref()
                .and_then(|options| options.map_entry)
                .unwrap_or(false)
        })
        .map(|(index, nested)| {
            let mut nested_path = path.clone();
            nested_path.extend([3, index as i32]);
            collect_message(
                nested,
                &full_name,
                nested_path,
                comments,
                spans,
                locations,
                pool,
            )
        })
        .collect();
    let enums = message
        .enum_type
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let mut enum_path = path.clone();
            enum_path.extend([4, index as i32]);
            collect_enum(value, &full_name, enum_path, comments, spans, locations)
        })
        .collect();
    ProtoMessage {
        description: comment(comments, &path),
        full_name,
        fields,
        nested,
        enums,
        name,
    }
}

fn collect_enum(
    value: &EnumDescriptorProto,
    parent: &str,
    path: Vec<i32>,
    comments: &HashMap<Vec<i32>, String>,
    spans: &HashMap<Vec<i32>, (usize, usize)>,
    locations: &mut HashMap<String, (usize, usize)>,
) -> ProtoEnum {
    let name = value.name.clone().unwrap_or_default();
    let full_name = qualify(parent, &name);
    if let Some(position) = spans.get(&path) {
        locations.insert(full_name.clone(), *position);
    }
    ProtoEnum {
        full_name,
        description: comment(comments, &path),
        values: value
            .value
            .iter()
            .map(|value| {
                (
                    value.name.clone().unwrap_or_default(),
                    value.number.unwrap_or_default(),
                )
            })
            .collect(),
        name,
    }
}

fn field_type_label(field: &FieldDescriptorProto, pool: &DescriptorPool) -> String {
    let base = if let Some(type_name) = field.type_name.as_deref() {
        let name = type_name.trim_start_matches('.');
        if let Some(message) = pool.get_message_by_name(name)
            && message.is_map_entry()
        {
            let key = kind_label(&message.map_entry_key_field().kind());
            let value = kind_label(&message.map_entry_value_field().kind());
            return format!("map<{key}, {value}>");
        }
        name.to_string()
    } else {
        scalar_label(field.r#type.unwrap_or_default()).to_string()
    };
    if field.label() == Label::Repeated {
        format!("repeated {base}")
    } else if field.label() == Label::Required {
        format!("required {base}")
    } else {
        base
    }
}

fn scalar_label(kind: i32) -> &'static str {
    use prost_types::field_descriptor_proto::Type;
    match Type::try_from(kind) {
        Ok(Type::Double) => "double",
        Ok(Type::Float) => "float",
        Ok(Type::Int64) => "int64",
        Ok(Type::Uint64) => "uint64",
        Ok(Type::Int32) => "int32",
        Ok(Type::Fixed64) => "fixed64",
        Ok(Type::Fixed32) => "fixed32",
        Ok(Type::Bool) => "bool",
        Ok(Type::String) => "string",
        Ok(Type::Bytes) => "bytes",
        Ok(Type::Uint32) => "uint32",
        Ok(Type::Sfixed32) => "sfixed32",
        Ok(Type::Sfixed64) => "sfixed64",
        Ok(Type::Sint32) => "sint32",
        Ok(Type::Sint64) => "sint64",
        _ => "message",
    }
}

pub(crate) fn kind_label(kind: &Kind) -> String {
    match kind {
        Kind::Double => "double".to_string(),
        Kind::Float => "float".to_string(),
        Kind::Int32 => "int32".to_string(),
        Kind::Int64 => "int64".to_string(),
        Kind::Uint32 => "uint32".to_string(),
        Kind::Uint64 => "uint64".to_string(),
        Kind::Sint32 => "sint32".to_string(),
        Kind::Sint64 => "sint64".to_string(),
        Kind::Fixed32 => "fixed32".to_string(),
        Kind::Fixed64 => "fixed64".to_string(),
        Kind::Sfixed32 => "sfixed32".to_string(),
        Kind::Sfixed64 => "sfixed64".to_string(),
        Kind::Bool => "bool".to_string(),
        Kind::String => "string".to_string(),
        Kind::Bytes => "bytes".to_string(),
        Kind::Message(message) => message.full_name().to_string(),
        Kind::Enum(value) => value.full_name().to_string(),
    }
}

/// Renders a message descriptor as a JSON-schema-like value for the preview schema tree.
pub(crate) fn message_schema_value(message: &MessageDescriptor, depth: usize) -> serde_json::Value {
    let mut visited = std::collections::HashSet::new();
    message_schema_value_inner(message, depth, &mut visited)
}

fn kind_schema_value(
    kind: Kind,
    depth: usize,
    visited: &mut std::collections::HashSet<String>,
) -> serde_json::Value {
    use serde_json::json;
    match kind {
        Kind::Message(nested) => message_schema_value_inner(&nested, depth + 1, visited),
        Kind::Enum(value) => {
            let names = value
                .values()
                .map(|value| serde_json::Value::String(value.name().to_string()))
                .collect::<Vec<_>>();
            json!({ "type": "string", "enum": names })
        }
        kind => json!({ "type": kind_label(&kind) }),
    }
}

fn message_schema_value_inner(
    message: &MessageDescriptor,
    depth: usize,
    visited: &mut std::collections::HashSet<String>,
) -> serde_json::Value {
    use serde_json::json;
    if depth > 6 || !visited.insert(message.full_name().to_string()) {
        return json!({"type": "object"});
    }
    let mut properties = serde_json::Map::new();
    for field in message.fields() {
        let schema = if field.is_map() {
            let value_schema = match field.kind() {
                Kind::Message(entry) => entry
                    .get_field_by_name("value")
                    .map(|val_field| kind_schema_value(val_field.kind(), depth, visited))
                    .unwrap_or_else(|| json!({ "type": "object" })),
                other => kind_schema_value(other, depth, visited),
            };
            json!({ "type": "object", "additionalProperties": value_schema })
        } else {
            let schema = kind_schema_value(field.kind(), depth, visited);
            if field.is_list() {
                json!({ "type": "array", "items": schema })
            } else {
                schema
            }
        };
        properties.insert(field.name().to_string(), schema);
    }
    visited.remove(message.full_name());
    json!({ "type": "object", "properties": properties })
}
