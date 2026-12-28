//! gRPC server reflection: discovering services and resolving method descriptors.

use std::collections::{HashSet, VecDeque};
use std::time::Duration;

use prost::Message as _;
use prost_reflect::DescriptorPool;
use prost_types::{FileDescriptorProto, FileDescriptorSet};
use tonic::transport::Channel;
use tonic_reflection::pb::{v1 as reflection_v1, v1alpha as reflection_v1alpha};

use crate::proto::ProtoModel;

const MAX_REFLECTED_FILES: usize = 256;
const REFLECTION_RPC_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug)]
enum ReflectionRequest {
    ListServices,
    FileContainingSymbol,
    FileByFilename,
}

#[derive(Debug)]
enum ReflectionAnswer {
    Services(Vec<String>),
    Files(Vec<Vec<u8>>),
}

#[derive(Debug)]
struct ReflectionError {
    message: String,
    unimplemented: bool,
}

impl ReflectionError {
    fn from_status(status: tonic::Status) -> Self {
        Self {
            unimplemented: status.code() == tonic::Code::Unimplemented,
            message: format!("{}: {}", status.code(), status.message()),
        }
    }

    fn from_error_response(code: i32, message: String) -> Self {
        Self {
            unimplemented: code == 12,
            message: format!("{message} (gRPC status {code})"),
        }
    }
}

/// Lists fully-qualified service names exposed by the server's reflection service.
pub async fn list_services(channel: &Channel) -> Result<Vec<String>, String> {
    let answer = reflection_request(channel, ReflectionRequest::ListServices, "")
        .await
        .map_err(|error| error.message)?;
    match answer {
        ReflectionAnswer::Services(services) => Ok(services),
        ReflectionAnswer::Files(_) => Err("Unexpected reflection response".to_string()),
    }
}

/// Discovers every service on the server and builds a browsable proto model from it.
pub async fn reflected_model(channel: &Channel, target_label: &str) -> Result<ProtoModel, String> {
    let services = list_services(channel).await?;
    if services.is_empty() {
        return Err("The server exposes no services through reflection".to_string());
    }
    let mut files: Vec<FileDescriptorProto> = Vec::new();
    let mut seen = HashSet::new();
    let mut pending_deps: VecDeque<String> = VecDeque::new();
    let mut queued_deps = HashSet::new();

    let ingest_files = |raw: Vec<Vec<u8>>,
                        files: &mut Vec<FileDescriptorProto>,
                        seen: &mut HashSet<String>,
                        pending_deps: &mut VecDeque<String>,
                        queued_deps: &mut HashSet<String>|
     -> Result<(), String> {
        for bytes in raw {
            let file = FileDescriptorProto::decode(bytes.as_slice())
                .map_err(|error| format!("Invalid descriptor from reflection: {error}"))?;
            let name = file.name.clone().unwrap_or_default();
            if seen.insert(name) {
                for dep in &file.dependency {
                    if !seen.contains(dep) && queued_deps.insert(dep.clone()) {
                        pending_deps.push_back(dep.clone());
                    }
                }
                files.push(file);
                if files.len() >= MAX_REFLECTED_FILES {
                    break;
                }
            }
        }
        Ok(())
    };

    for service in &services {
        if files.len() >= MAX_REFLECTED_FILES {
            break;
        }
        let answer = reflection_request(channel, ReflectionRequest::FileContainingSymbol, service)
            .await
            .map_err(|error| error.message)?;
        let ReflectionAnswer::Files(raw) = answer else {
            continue;
        };
        ingest_files(
            raw,
            &mut files,
            &mut seen,
            &mut pending_deps,
            &mut queued_deps,
        )?;
    }

    while let Some(filename) = pending_deps.pop_front() {
        if files.len() >= MAX_REFLECTED_FILES {
            break;
        }
        if seen.contains(&filename) {
            continue;
        }
        let Ok(ReflectionAnswer::Files(raw)) =
            reflection_request(channel, ReflectionRequest::FileByFilename, &filename).await
        else {
            continue;
        };
        ingest_files(
            raw,
            &mut files,
            &mut seen,
            &mut pending_deps,
            &mut queued_deps,
        )?;
    }

    let pool = DescriptorPool::from_file_descriptor_set(FileDescriptorSet { file: files })
        .map_err(|error| format!("Invalid descriptor from reflection: {error}"))?;
    Ok(ProtoModel::from_reflected_pool(pool, target_label))
}

/// Builds a descriptor pool from the raw `FileDescriptorProto`s a reflection server returns.
#[cfg_attr(not(test), allow(dead_code))]
pub fn pool_from_file_descriptors(files: Vec<Vec<u8>>) -> Result<DescriptorPool, String> {
    let mut set = FileDescriptorSet::default();
    for bytes in files {
        set.file.push(
            FileDescriptorProto::decode(bytes.as_slice())
                .map_err(|error| format!("Invalid descriptor from reflection: {error}"))?,
        );
    }
    DescriptorPool::from_file_descriptor_set(set)
        .map_err(|error| format!("Invalid descriptor from reflection: {error}"))
}

async fn reflection_request(
    channel: &Channel,
    request: ReflectionRequest,
    symbol: &str,
) -> Result<ReflectionAnswer, ReflectionError> {
    match reflection_request_v1(channel, request, symbol).await {
        Ok(answer) => Ok(answer),
        Err(error) if error.unimplemented => {
            match reflection_request_v1alpha(channel, request, symbol).await {
                Ok(answer) => Ok(answer),
                Err(alpha) => Err(ReflectionError {
                    message: format!("{} (v1alpha: {})", error.message, alpha.message),
                    unimplemented: true,
                }),
            }
        }
        Err(error) => Err(error),
    }
}

async fn reflection_request_v1(
    channel: &Channel,
    request: ReflectionRequest,
    symbol: &str,
) -> Result<ReflectionAnswer, ReflectionError> {
    use reflection_v1::{
        ServerReflectionRequest, server_reflection_request::MessageRequest,
        server_reflection_response::MessageResponse,
    };
    let message_request = match request {
        ReflectionRequest::ListServices => MessageRequest::ListServices(String::new()),
        ReflectionRequest::FileContainingSymbol => {
            MessageRequest::FileContainingSymbol(symbol.to_string())
        }
        ReflectionRequest::FileByFilename => MessageRequest::FileByFilename(symbol.to_string()),
    };
    let mut client =
        reflection_v1::server_reflection_client::ServerReflectionClient::new(channel.clone());
    let mut rpc_request = tonic::Request::new(tokio_stream::iter([ServerReflectionRequest {
        host: String::new(),
        message_request: Some(message_request),
    }]));
    rpc_request.set_timeout(REFLECTION_RPC_TIMEOUT);
    let mut stream = client
        .server_reflection_info(rpc_request)
        .await
        .map_err(ReflectionError::from_status)?
        .into_inner();
    let response = stream
        .message()
        .await
        .map_err(ReflectionError::from_status)?
        .ok_or_else(|| ReflectionError {
            message: "The reflection stream ended without a response".to_string(),
            unimplemented: false,
        })?;
    match response.message_response {
        Some(MessageResponse::ListServicesResponse(list)) => Ok(ReflectionAnswer::Services(
            list.service
                .into_iter()
                .map(|service| service.name)
                .collect(),
        )),
        Some(MessageResponse::FileDescriptorResponse(files)) => {
            Ok(ReflectionAnswer::Files(files.file_descriptor_proto))
        }
        Some(MessageResponse::ErrorResponse(error)) => Err(ReflectionError::from_error_response(
            error.error_code,
            error.error_message,
        )),
        _ => Err(ReflectionError {
            message: "Unexpected reflection response".to_string(),
            unimplemented: false,
        }),
    }
}

async fn reflection_request_v1alpha(
    channel: &Channel,
    request: ReflectionRequest,
    symbol: &str,
) -> Result<ReflectionAnswer, ReflectionError> {
    use reflection_v1alpha::{
        ServerReflectionRequest, server_reflection_request::MessageRequest,
        server_reflection_response::MessageResponse,
    };
    let message_request = match request {
        ReflectionRequest::ListServices => MessageRequest::ListServices(String::new()),
        ReflectionRequest::FileContainingSymbol => {
            MessageRequest::FileContainingSymbol(symbol.to_string())
        }
        ReflectionRequest::FileByFilename => MessageRequest::FileByFilename(symbol.to_string()),
    };
    let mut client =
        reflection_v1alpha::server_reflection_client::ServerReflectionClient::new(channel.clone());
    let mut rpc_request = tonic::Request::new(tokio_stream::iter([ServerReflectionRequest {
        host: String::new(),
        message_request: Some(message_request),
    }]));
    rpc_request.set_timeout(REFLECTION_RPC_TIMEOUT);
    let mut stream = client
        .server_reflection_info(rpc_request)
        .await
        .map_err(ReflectionError::from_status)?
        .into_inner();
    let response = stream
        .message()
        .await
        .map_err(ReflectionError::from_status)?
        .ok_or_else(|| ReflectionError {
            message: "The reflection stream ended without a response".to_string(),
            unimplemented: false,
        })?;
    match response.message_response {
        Some(MessageResponse::ListServicesResponse(list)) => Ok(ReflectionAnswer::Services(
            list.service
                .into_iter()
                .map(|service| service.name)
                .collect(),
        )),
        Some(MessageResponse::FileDescriptorResponse(files)) => {
            Ok(ReflectionAnswer::Files(files.file_descriptor_proto))
        }
        Some(MessageResponse::ErrorResponse(error)) => Err(ReflectionError::from_error_response(
            error.error_code,
            error.error_message,
        )),
        _ => Err(ReflectionError {
            message: "Unexpected reflection response".to_string(),
            unimplemented: false,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebuilds_a_pool_from_serialized_descriptors() {
        let source = r#"
syntax = "proto3";
package demo;
service Greeter { rpc SayHello(Hello) returns (Hello); }
message Hello { string name = 1; }
"#;
        let analysis = crate::proto::analyze(source, None, &[]);
        let descriptor_set = analysis.descriptor_set.expect("descriptor set");
        let files = descriptor_set
            .file
            .iter()
            .map(|file| file.encode_to_vec())
            .collect::<Vec<_>>();
        let pool = pool_from_file_descriptors(files).expect("pool");
        let service = pool.get_service_by_name("demo.Greeter").expect("service");
        assert_eq!(service.methods().count(), 1);
        assert!(pool.get_message_by_name("demo.Hello").is_some());
    }

    #[test]
    fn rejects_malformed_descriptors() {
        assert!(pool_from_file_descriptors(vec![vec![0xff, 0xff]]).is_err());
    }

    #[test]
    fn lists_services_and_builds_a_model_from_a_reflection_server() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            use tonic::transport::Server;

            use crate::grpc::target::{connect, parse_target};

            let source = r#"
syntax = "proto3";
package demo;
service Greeter { rpc SayHello(Hello) returns (Hello); }
message Hello { string name = 1; }
"#;
            let analysis = crate::proto::analyze(source, None, &[]);
            let descriptor_set = analysis.descriptor_set.expect("descriptor set");
            let encoded = descriptor_set.encode_to_vec();
            let reflection = tonic_reflection::server::Builder::configure()
                .register_encoded_file_descriptor_set(&encoded)
                .build_v1()
                .expect("reflection service");

            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let incoming = tokio_stream::wrappers::TcpListenerStream::new(listener);
            let server = tokio::spawn(async move {
                Server::builder()
                    .add_service(reflection)
                    .serve_with_incoming(incoming)
                    .await
            });

            let target = parse_target(&format!("http://{address}")).unwrap();
            let channel = connect(&target).await.unwrap();
            let services = list_services(&channel).await.expect("services");
            assert!(
                services.contains(&"demo.Greeter".to_string()),
                "{services:?}"
            );

            let model = reflected_model(&channel, "test").await.expect("model");
            assert!(
                model
                    .services
                    .iter()
                    .any(|service| service.full_name == "demo.Greeter"),
                "{:?}",
                model.services
            );
            assert!(model.message("demo.Hello").is_some());
            server.abort();
        });
    }
}
