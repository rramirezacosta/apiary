//! Adapts a compiled [`ProtoModel`] to the preview's OpenAPI-shaped model.
//!
//! gRPC methods are presented as operations so the existing endpoint list, operation cards
//! and schema tree can browse `.proto` documents without a parallel UI.

use serde_json::{Value, json};

use super::model::{ProtoEnum, ProtoModel};
use crate::api::{ApiInfo, GrpcOperation, Operation, Response, TagInfo};

pub fn preview_api_info(model: &ProtoModel) -> ApiInfo {
    let mut schemas = Vec::new();
    for message in model.all_messages() {
        if let Some(descriptor) = model.message(&message.full_name) {
            schemas.push((message.full_name.clone(), model.message_schema(&descriptor)));
        }
    }
    for message in model.all_messages() {
        collect_enum_schemas(&message.enums, &mut schemas);
    }
    collect_enum_schemas(&model.enums, &mut schemas);

    let title = if model.package.is_empty() {
        model.file_name.clone()
    } else {
        model.package.clone()
    };
    ApiInfo {
        title,
        version: model.syntax.clone(),
        description: String::new(),
        servers: Vec::new(),
        server_infos: Vec::new(),
        tags: model
            .services
            .iter()
            .map(|service| TagInfo {
                name: service.full_name.clone(),
                description: service.description.clone(),
                external_docs: None,
            })
            .collect(),
        schemas,
        security_schemes: Vec::new(),
        external_docs: None,
        contact_url: None,
        license_url: None,
    }
}

fn collect_enum_schemas(enums: &[ProtoEnum], schemas: &mut Vec<(String, Value)>) {
    for enumeration in enums {
        schemas.push((
            enumeration.full_name.clone(),
            json!({
                "type": "string",
                "enum": enumeration.values.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>(),
            }),
        ));
    }
}

pub fn preview_operations(model: &ProtoModel) -> Vec<Operation> {
    let mut operations = Vec::new();
    for service in &model.services {
        for method in &service.methods {
            let input_schema = model
                .message(&method.input_type)
                .map(|message| model.message_schema(&message))
                .unwrap_or_else(|| json!({ "type": "object" }));
            let output_schema = model
                .message(&method.output_type)
                .map(|message| model.message_schema(&message))
                .unwrap_or_else(|| json!({ "type": "object" }));
            operations.push(Operation {
                method: "GRPC".to_string(),
                path: format!("/{}", method.full_name),
                tag: service.full_name.clone(),
                summary: method.streaming_label().to_string(),
                description: method.description.clone(),
                operation_id: method.full_name.clone(),
                deprecated: false,
                secured: false,
                is_webhook: false,
                callbacks: Vec::new(),
                servers: Vec::new(),
                server_infos: Vec::new(),
                parameters: Vec::new(),
                request_body: Some(json!({
                    "required": true,
                    "description": format!("Request message `{}`", method.input_type),
                    "content": {
                        "application/json": { "schema": input_schema },
                    },
                })),
                responses: vec![Response {
                    status: "0".to_string(),
                    description: "OK".to_string(),
                    headers: Vec::new(),
                    content: vec![(
                        "application/json".to_string(),
                        json!({ "schema": output_schema }),
                    )],
                }],
                external_docs: None,
                grpc: Some(GrpcOperation {
                    method_path: method.full_name.clone(),
                    input_type: method.input_type.clone(),
                    output_type: method.output_type.clone(),
                    streaming_label: method.streaming_label().to_string(),
                    client_streaming: method.client_streaming,
                }),
            });
        }
    }
    operations
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> ProtoModel {
        let source = r#"
syntax = "proto3";
package demo.v1;

// Greets callers.
service Greeter {
  // Unary hello.
  rpc SayHello(HelloRequest) returns (HelloReply);
  // Streams hellos.
  rpc StreamHellos(HelloRequest) returns (stream HelloReply);
}

message HelloRequest { string name = 1; }
message HelloReply { string message = 1; }
"#;
        crate::proto::analyze(source, None, &[])
            .model
            .expect("model")
    }

    #[test]
    fn maps_services_and_methods_to_preview_operations() {
        let operations = preview_operations(&model());
        assert_eq!(operations.len(), 2);
        let unary = &operations[0];
        assert_eq!(unary.method, "GRPC");
        assert_eq!(unary.path, "/demo.v1.Greeter/SayHello");
        assert_eq!(unary.tag, "demo.v1.Greeter");
        assert_eq!(unary.summary, "unary");
        let grpc = unary.grpc.as_ref().expect("grpc metadata");
        assert_eq!(grpc.input_type, "demo.v1.HelloRequest");
        assert_eq!(grpc.output_type, "demo.v1.HelloReply");
        assert_eq!(grpc.streaming_label, "unary");
        let streaming = &operations[1];
        assert_eq!(streaming.summary, "server streaming");
        assert_eq!(
            streaming
                .grpc
                .as_ref()
                .expect("grpc metadata")
                .streaming_label,
            "server streaming"
        );
    }

    #[test]
    fn exposes_messages_and_enums_as_preview_schemas() {
        let info = preview_api_info(&model());
        assert_eq!(info.title, "demo.v1");
        let names = info
            .schemas
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>();
        assert!(names.contains(&"demo.v1.HelloRequest"), "{names:?}");
        assert!(names.contains(&"demo.v1.HelloReply"), "{names:?}");
    }
}
