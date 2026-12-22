//! gRPC server reflection: discovering services and resolving method descriptors.

use prost::Message as _;
use prost_reflect::{DescriptorPool, MethodDescriptor};
use prost_types::{FileDescriptorProto, FileDescriptorSet};
use tonic::transport::Channel;
use tonic_reflection::pb::{v1 as reflection_v1, v1alpha as reflection_v1alpha};

/// A method resolved from a server's reflection service.
#[derive(Clone, Debug)]
pub struct ReflectedMethod {
    pub pool: DescriptorPool,
    pub method: MethodDescriptor,
    pub service_name: String,
}

#[derive(Clone, Copy, Debug)]
enum ReflectionRequest {
    ListServices,
    FileContainingSymbol,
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

/// Resolves a method (e.g. `demo.v1.Greeter/SayHello` or `demo.v1.Greeter.SayHello`)
/// into a descriptor pool and method descriptor.
pub async fn resolve_method(channel: &Channel, method_path: &str) -> Result<ReflectedMethod, String> {
    let normalized = method_path.trim().trim_start_matches('/');
    let (service_name, method_name) = if let Some((service, method)) = normalized.split_once('/') {
        (service, method)
    } else if let Some((service, method)) = normalized.rsplit_once('.') {
        (service, method)
    } else {
        return Err(format!("`{method_path}` is not a gRPC method path"));
    };
    if service_name.is_empty() || method_name.is_empty() {
        return Err(format!("`{method_path}` is not a gRPC method path"));
    }
    let answer = reflection_request(
        channel,
        ReflectionRequest::FileContainingSymbol,
        service_name,
    )
    .await
    .map_err(|error| error.message)?;
    let files = match answer {
        ReflectionAnswer::Files(files) => files,
        ReflectionAnswer::Services(_) => {
            return Err("Unexpected reflection response".to_string());
        }
    };
    let pool = pool_from_file_descriptors(files)?;
    let service = pool
        .get_service_by_name(service_name)
        .ok_or_else(|| format!("The server did not describe service `{service_name}`"))?;
    let method = service
        .methods()
        .find(|method| method.name() == method_name)
        .ok_or_else(|| format!("Service `{service_name}` has no method `{method_name}`"))?;
    Ok(ReflectedMethod {
        pool,
        method,
        service_name: service_name.to_string(),
    })
}

/// Builds a descriptor pool from the raw `FileDescriptorProto`s a reflection server returns.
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
        ServerReflectionRequest,
        server_reflection_request::MessageRequest,
        server_reflection_response::MessageResponse,
    };
    let message_request = match request {
        ReflectionRequest::ListServices => MessageRequest::ListServices(String::new()),
        ReflectionRequest::FileContainingSymbol => {
            MessageRequest::FileContainingSymbol(symbol.to_string())
        }
    };
    let mut client =
        reflection_v1::server_reflection_client::ServerReflectionClient::new(channel.clone());
    let mut stream = client
        .server_reflection_info(tokio_stream::iter([ServerReflectionRequest {
            host: String::new(),
            message_request: Some(message_request),
        }]))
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
            list.service.into_iter().map(|service| service.name).collect(),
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
        ServerReflectionRequest,
        server_reflection_request::MessageRequest,
        server_reflection_response::MessageResponse,
    };
    let message_request = match request {
        ReflectionRequest::ListServices => MessageRequest::ListServices(String::new()),
        ReflectionRequest::FileContainingSymbol => {
            MessageRequest::FileContainingSymbol(symbol.to_string())
        }
    };
    let mut client =
        reflection_v1alpha::server_reflection_client::ServerReflectionClient::new(channel.clone());
    let mut stream = client
        .server_reflection_info(tokio_stream::iter([ServerReflectionRequest {
            host: String::new(),
            message_request: Some(message_request),
        }]))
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
            list.service.into_iter().map(|service| service.name).collect(),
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
}
