//! Invoking gRPC methods with descriptor-backed dynamic messages.

use std::time::{Duration, Instant};

use prost_reflect::{DynamicMessage, MethodDescriptor};
use tonic::{
    Request, Status,
    metadata::{MetadataKey, MetadataMap, MetadataValue},
    transport::Channel,
};

use super::codec::DynamicCodec;

/// Everything observed from one gRPC call: decoded messages and the final status.
#[derive(Clone, Debug, Default)]
pub struct GrpcOutcome {
    pub messages: Vec<DynamicMessage>,
    /// gRPC status code (0 = OK).
    pub status_code: i32,
    pub status_name: String,
    pub status_message: String,
    /// Initial metadata plus trailers merged by tonic.
    pub metadata: Vec<(String, String)>,
    pub elapsed: Duration,
}

impl GrpcOutcome {
    pub fn is_ok(&self) -> bool {
        self.status_code == 0
    }
}

/// Alias kept for the request-tab state.
pub type GrpcCall = GrpcOutcome;

/// Sends a single request message and waits for the single response message.
pub async fn call_unary(
    channel: Channel,
    method: MethodDescriptor,
    message: DynamicMessage,
    metadata: Vec<(String, String)>,
    deadline: Option<Duration>,
) -> GrpcOutcome {
    let started = Instant::now();
    let path = format!(
        "/{}/{}",
        method.parent_service().full_name(),
        method.name()
    )
    .parse::<tonic::codegen::http::uri::PathAndQuery>();
    let path = match path {
        Ok(path) => path,
        Err(error) => {
            return failed(
                2,
                "Unknown",
                format!("Invalid method path: {error}"),
                Vec::new(),
                started.elapsed(),
            );
        }
    };
    let metadata = match metadata_map(&metadata) {
        Ok(metadata) => metadata,
        Err(error) => {
            return failed(3, "InvalidArgument", error, Vec::new(), started.elapsed());
        }
    };
    let mut request = Request::new(message);
    *request.metadata_mut() = metadata;
    if let Some(deadline) = deadline {
        request.set_timeout(deadline);
    }

    let mut grpc = tonic::client::Grpc::new(channel);
    if let Err(error) = grpc.ready().await {
        return failed(
            14,
            "Unavailable",
            format!("Service was not ready: {error}"),
            Vec::new(),
            started.elapsed(),
        );
    }
    match grpc
        .unary(request, path, DynamicCodec::new(method.input(), method.output()))
        .await
    {
        Ok(response) => {
            let metadata = metadata_pairs(response.metadata());
            GrpcOutcome {
                messages: vec![response.into_inner()],
                status_code: 0,
                status_name: "OK".to_string(),
                status_message: String::new(),
                metadata,
                elapsed: started.elapsed(),
            }
        }
        Err(status) => failed_from_status(status, started.elapsed()),
    }
}

fn failed(
    status_code: i32,
    status_name: &str,
    status_message: String,
    metadata: Vec<(String, String)>,
    elapsed: Duration,
) -> GrpcOutcome {
    GrpcOutcome {
        messages: Vec::new(),
        status_code,
        status_name: status_name.to_string(),
        status_message,
        metadata,
        elapsed,
    }
}

fn failed_from_status(status: Status, elapsed: Duration) -> GrpcOutcome {
    GrpcOutcome {
        messages: Vec::new(),
        status_code: status.code() as i32,
        status_name: format!("{:?}", status.code()),
        status_message: status.message().to_string(),
        metadata: metadata_pairs(status.metadata()),
        elapsed,
    }
}

/// Converts editable `(name, value)` rows into tonic metadata.
pub fn metadata_map(pairs: &[(String, String)]) -> Result<MetadataMap, String> {
    let mut map = MetadataMap::new();
    for (name, value) in pairs {
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let key = MetadataKey::from_bytes(name.as_bytes())
            .map_err(|error| format!("Invalid metadata key `{name}`: {error}"))?;
        if name.ends_with("-bin") {
            return Err(format!(
                "Binary metadata `{name}` is not supported; use an ASCII metadata key"
            ));
        }
        let value = MetadataValue::try_from(value.as_bytes())
            .map_err(|error| format!("Invalid metadata value for `{name}`: {error}"))?;
        map.insert(key, value);
    }
    Ok(map)
}

/// Renders metadata for display, base64-encoding binary values.
pub fn metadata_pairs(metadata: &MetadataMap) -> Vec<(String, String)> {
    use tonic::metadata::KeyAndValueRef;
    metadata
        .iter()
        .map(|entry| match entry {
            KeyAndValueRef::Ascii(key, value) => (
                key.as_str().to_string(),
                value
                    .to_str()
                    .map(str::to_string)
                    .unwrap_or_else(|_| format!("<{} bytes>", value.as_bytes().len())),
            ),
            KeyAndValueRef::Binary(key, value) => {
                use base64::Engine as _;
                let raw = value.to_bytes().unwrap_or_default();
                (
                    key.as_str().to_string(),
                    base64::engine::general_purpose::STANDARD.encode(raw),
                )
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_and_renders_metadata() {
        let map = metadata_map(&[
            ("authorization".to_string(), "Bearer token".to_string()),
            ("x-trace-id".to_string(), "abc".to_string()),
            (" ".to_string(), "ignored".to_string()),
        ])
        .unwrap();
        let pairs = metadata_pairs(&map);
        assert!(pairs.contains(&("authorization".to_string(), "Bearer token".to_string())));
        assert!(pairs.contains(&("x-trace-id".to_string(), "abc".to_string())));
        assert_eq!(pairs.len(), 2);
    }

    #[test]
    fn rejects_invalid_metadata() {
        assert!(metadata_map(&[("bad key".to_string(), "v".to_string())]).is_err());
        assert!(metadata_map(&[("x-bin".to_string(), "AA==".to_string())]).is_err());
    }

    #[test]
    fn reports_failed_statuses() {
        let outcome = failed_from_status(Status::unavailable("no server"), Duration::ZERO);
        assert_eq!(outcome.status_code, 14);
        assert_eq!(outcome.status_name, "Unavailable");
        assert_eq!(outcome.status_message, "no server");
        assert!(!outcome.is_ok());
    }

    #[test]
    fn calls_a_unary_method_end_to_end() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            use tonic::codegen::{Service, http};
            use tonic::transport::Server;

            use crate::grpc::target::{connect, parse_target};
            use crate::grpc::DynamicCodec;
            use prost_reflect::{
                DynamicMessage, MessageDescriptor, ReflectMessage as _, Value,
            };
            use std::pin::Pin;
            use std::task::{Context, Poll};

            #[derive(Clone)]
            struct TestGreeter {
                method: MethodDescriptor,
            }

            impl tonic::server::NamedService for TestGreeter {
                const NAME: &'static str = "demo.Greeter";
            }

            struct EchoService {
                output: MessageDescriptor,
            }

            impl tonic::server::UnaryService<DynamicMessage> for EchoService {
                type Response = DynamicMessage;
                type Future = Pin<
                    Box<
                        dyn std::future::Future<
                                Output = Result<tonic::Response<DynamicMessage>, Status>,
                            > + Send,
                    >,
                >;

                fn call(&mut self, request: tonic::Request<DynamicMessage>) -> Self::Future {
                    let output = self.output.clone();
                    let input = request.into_inner();
                    Box::pin(async move {
                        let name = input
                            .get_field_by_name("name")
                            .and_then(|value| value.as_str().map(str::to_string))
                            .unwrap_or_default();
                        let mut reply = DynamicMessage::new(output);
                        let field = reply.descriptor().get_field_by_name("message").unwrap();
                        reply.set_field(&field, Value::String(format!("Hello {name}")));
                        Ok(tonic::Response::new(reply))
                    })
                }
            }

            impl Service<http::Request<tonic::body::Body>> for TestGreeter {
                type Response = http::Response<tonic::body::Body>;
                type Error = std::convert::Infallible;
                type Future = Pin<
                    Box<
                        dyn std::future::Future<Output = Result<Self::Response, Self::Error>>
                            + Send,
                    >,
                >;

                fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
                    Poll::Ready(Ok(()))
                }

                fn call(&mut self, request: http::Request<tonic::body::Body>) -> Self::Future {
                    let method = self.method.clone();
                    Box::pin(async move {
                        let mut grpc = tonic::server::Grpc::new(DynamicCodec::new(
                            method.output(),
                            method.input(),
                        ));
                        let response = grpc
                            .unary(
                                EchoService {
                                    output: method.output(),
                                },
                                request,
                            )
                            .await;
                        Ok(response)
                    })
                }
            }

            let source = r#"
syntax = "proto3";
package demo;
service Greeter { rpc SayHello(HelloRequest) returns (HelloReply); }
message HelloRequest { string name = 1; }
message HelloReply { string message = 1; }
"#;
            let model = crate::proto::analyze(source, None, &[]).model.expect("model");
            let method = model
                .pool
                .get_service_by_name("demo.Greeter")
                .expect("service")
                .methods()
                .next()
                .expect("method");

            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let incoming = tokio_stream::wrappers::TcpListenerStream::new(listener);
            let server_method = method.clone();
            let server = tokio::spawn(async move {
                Server::builder()
                    .add_service(TestGreeter {
                        method: server_method,
                    })
                    .serve_with_incoming(incoming)
                    .await
            });

            let target = parse_target(&format!("http://{address}")).unwrap();
            let channel = connect(&target).await.unwrap();
            let request =
                crate::proto::message_from_json(method.input(), r#"{"name":"Ada"}"#).unwrap();
            let outcome = call_unary(
                channel,
                method,
                request,
                vec![("x-test".to_string(), "1".to_string())],
                Some(Duration::from_secs(5)),
            )
            .await;
            assert!(
                outcome.is_ok(),
                "{}: {}",
                outcome.status_name,
                outcome.status_message
            );
            assert_eq!(outcome.messages.len(), 1);
            let json = crate::proto::message_to_json(&outcome.messages[0]).unwrap();
            assert!(json.contains("Hello Ada"), "{json}");
            server.abort();
        });
    }
}
