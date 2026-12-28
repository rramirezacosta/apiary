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

/// Sends a single request message and waits for the single response message.
pub async fn call_unary(
    channel: Channel,
    method: MethodDescriptor,
    message: DynamicMessage,
    metadata: Vec<(String, String)>,
    deadline: Option<Duration>,
) -> GrpcOutcome {
    let started = Instant::now();
    let path = format!("/{}/{}", method.parent_service().full_name(), method.name())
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
        .unary(
            request,
            path,
            DynamicCodec::new(method.input(), method.output()),
        )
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

/// Opens a server-streaming call, returning the decoded response stream.
pub async fn call_server_streaming(
    channel: Channel,
    method: MethodDescriptor,
    message: DynamicMessage,
    metadata: Vec<(String, String)>,
    deadline: Option<Duration>,
) -> Result<tonic::Streaming<DynamicMessage>, String> {
    let path = method_path(&method)?;
    let metadata = metadata_map(&metadata)?;
    let mut request = Request::new(message);
    *request.metadata_mut() = metadata;
    if let Some(deadline) = deadline {
        request.set_timeout(deadline);
    }
    let mut grpc = tonic::client::Grpc::new(channel);
    grpc.ready()
        .await
        .map_err(|error| format!("Service was not ready: {error}"))?;
    grpc.server_streaming(
        request,
        path,
        DynamicCodec::new(method.input(), method.output()),
    )
    .await
    .map(|response| response.into_inner())
    .map_err(format_status)
}

/// Sends a stream of request messages and waits for the single response message.
pub async fn call_client_streaming<S>(
    channel: Channel,
    method: MethodDescriptor,
    requests: S,
    metadata: Vec<(String, String)>,
    deadline: Option<Duration>,
) -> Result<DynamicMessage, String>
where
    S: tokio_stream::Stream<Item = DynamicMessage> + Send + 'static,
{
    let path = method_path(&method)?;
    let metadata = metadata_map(&metadata)?;
    let mut request = Request::new(requests);
    *request.metadata_mut() = metadata;
    if let Some(deadline) = deadline {
        request.set_timeout(deadline);
    }
    let mut grpc = tonic::client::Grpc::new(channel);
    grpc.ready()
        .await
        .map_err(|error| format!("Service was not ready: {error}"))?;
    grpc.client_streaming(
        request,
        path,
        DynamicCodec::new(method.input(), method.output()),
    )
    .await
    .map(|response| response.into_inner())
    .map_err(format_status)
}

/// Opens a bidirectional call: request messages are streamed in, responses are streamed out.
pub async fn call_streaming<S>(
    channel: Channel,
    method: MethodDescriptor,
    requests: S,
    metadata: Vec<(String, String)>,
    deadline: Option<Duration>,
) -> Result<tonic::Streaming<DynamicMessage>, String>
where
    S: tokio_stream::Stream<Item = DynamicMessage> + Send + 'static,
{
    let path = method_path(&method)?;
    let metadata = metadata_map(&metadata)?;
    let mut request = Request::new(requests);
    *request.metadata_mut() = metadata;
    if let Some(deadline) = deadline {
        request.set_timeout(deadline);
    }
    let mut grpc = tonic::client::Grpc::new(channel);
    grpc.ready()
        .await
        .map_err(|error| format!("Service was not ready: {error}"))?;
    grpc.streaming(
        request,
        path,
        DynamicCodec::new(method.input(), method.output()),
    )
    .await
    .map(|response| response.into_inner())
    .map_err(format_status)
}

fn method_path(
    method: &MethodDescriptor,
) -> Result<tonic::codegen::http::uri::PathAndQuery, String> {
    format!("/{}/{}", method.parent_service().full_name(), method.name())
        .parse()
        .map_err(|error| format!("Invalid method path: {error}"))
}

fn format_status(status: Status) -> String {
    if status.message().is_empty() {
        format!("{:?} ({})", status.code(), status.code() as i32)
    } else {
        format!("{:?}: {}", status.code(), status.message())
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
        let name = name.trim().to_ascii_lowercase();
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
        map.append(key, value);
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

            use crate::grpc::codec::DynamicCodec;
            use crate::grpc::target::{connect, parse_target};
            use prost_reflect::{DynamicMessage, MessageDescriptor, ReflectMessage as _, Value};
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
            let model = crate::proto::analyze(source, None, &[])
                .model
                .expect("model");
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

    #[test]
    fn streams_server_responses_end_to_end() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            use prost_reflect::{DynamicMessage, MessageDescriptor, ReflectMessage as _, Value};
            use std::pin::Pin;
            use std::task::{Context, Poll};
            use tonic::codegen::{Service, http};
            use tonic::transport::Server;

            use crate::grpc::codec::DynamicCodec;
            use crate::grpc::target::{connect, parse_target};

            #[derive(Clone)]
            struct TestCounter {
                method: MethodDescriptor,
            }

            impl tonic::server::NamedService for TestCounter {
                const NAME: &'static str = "demo.Counter";
            }

            struct CountService {
                output: MessageDescriptor,
            }

            impl tonic::server::ServerStreamingService<DynamicMessage> for CountService {
                type Response = DynamicMessage;
                type ResponseStream =
                    tokio_stream::Iter<std::vec::IntoIter<Result<DynamicMessage, Status>>>;
                type Future = Pin<
                    Box<
                        dyn std::future::Future<
                                Output = Result<tonic::Response<Self::ResponseStream>, Status>,
                            > + Send,
                    >,
                >;

                fn call(&mut self, request: tonic::Request<DynamicMessage>) -> Self::Future {
                    let output = self.output.clone();
                    let count = request
                        .into_inner()
                        .get_field_by_name("count")
                        .and_then(|value| value.as_i32())
                        .unwrap_or(0);
                    Box::pin(async move {
                        let messages = (0..count)
                            .map(|index| {
                                let mut reply = DynamicMessage::new(output.clone());
                                let field = reply.descriptor().get_field_by_name("index").unwrap();
                                reply.set_field(&field, Value::I32(index));
                                Ok(reply)
                            })
                            .collect::<Vec<_>>();
                        Ok(tonic::Response::new(tokio_stream::iter(messages)))
                    })
                }
            }

            impl Service<http::Request<tonic::body::Body>> for TestCounter {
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
                            .server_streaming(
                                CountService {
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
service Counter { rpc Count(CountRequest) returns (stream CountReply); }
message CountRequest { int32 count = 1; }
message CountReply { int32 index = 1; }
"#;
            let model = crate::proto::analyze(source, None, &[])
                .model
                .expect("model");
            let method = model
                .pool
                .get_service_by_name("demo.Counter")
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
                    .add_service(TestCounter {
                        method: server_method,
                    })
                    .serve_with_incoming(incoming)
                    .await
            });

            let target = parse_target(&format!("http://{address}")).unwrap();
            let channel = connect(&target).await.unwrap();
            let request =
                crate::proto::message_from_json(method.input(), r#"{"count":3}"#).unwrap();
            let mut stream = call_server_streaming(
                channel,
                method,
                request,
                Vec::new(),
                Some(Duration::from_secs(5)),
            )
            .await
            .expect("stream");
            let mut indices = Vec::new();
            while let Some(message) = stream.message().await.unwrap() {
                indices.push(
                    message
                        .get_field_by_name("index")
                        .and_then(|value| value.as_i32())
                        .unwrap_or(-1),
                );
            }
            assert_eq!(indices, vec![0, 1, 2]);
            server.abort();
        });
    }

    #[test]
    fn aggregates_client_stream_messages_end_to_end() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            use prost_reflect::{DynamicMessage, MessageDescriptor, ReflectMessage as _, Value};
            use std::pin::Pin;
            use std::task::{Context, Poll};
            use tonic::codegen::{Service, http};
            use tonic::transport::Server;

            use crate::grpc::codec::DynamicCodec;
            use crate::grpc::target::{connect, parse_target};

            #[derive(Clone)]
            struct TestAggregator {
                method: MethodDescriptor,
            }

            impl tonic::server::NamedService for TestAggregator {
                const NAME: &'static str = "demo.Aggregator";
            }

            struct SumService {
                output: MessageDescriptor,
            }

            impl tonic::server::ClientStreamingService<DynamicMessage> for SumService {
                type Response = DynamicMessage;
                type Future = Pin<
                    Box<
                        dyn std::future::Future<
                                Output = Result<tonic::Response<DynamicMessage>, Status>,
                            > + Send,
                    >,
                >;

                fn call(
                    &mut self,
                    request: tonic::Request<tonic::Streaming<DynamicMessage>>,
                ) -> Self::Future {
                    let output = self.output.clone();
                    Box::pin(async move {
                        let mut stream = request.into_inner();
                        let mut total = 0;
                        while let Some(message) = stream.message().await? {
                            total += message
                                .get_field_by_name("value")
                                .and_then(|value| value.as_i32())
                                .unwrap_or(0);
                        }
                        let mut reply = DynamicMessage::new(output);
                        let field = reply.descriptor().get_field_by_name("total").unwrap();
                        reply.set_field(&field, Value::I32(total));
                        Ok(tonic::Response::new(reply))
                    })
                }
            }

            impl Service<http::Request<tonic::body::Body>> for TestAggregator {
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
                            .client_streaming(
                                SumService {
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
service Aggregator { rpc Sum(stream SumRequest) returns (SumReply); }
message SumRequest { int32 value = 1; }
message SumReply { int32 total = 1; }
"#;
            let model = crate::proto::analyze(source, None, &[])
                .model
                .expect("model");
            let method = model
                .pool
                .get_service_by_name("demo.Aggregator")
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
                    .add_service(TestAggregator {
                        method: server_method,
                    })
                    .serve_with_incoming(incoming)
                    .await
            });

            let target = parse_target(&format!("http://{address}")).unwrap();
            let channel = connect(&target).await.unwrap();
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            for value in [1, 2] {
                let message = crate::proto::message_from_json(
                    method.input(),
                    &format!(r#"{{"value":{value}}}"#),
                )
                .unwrap();
                tx.send(message).unwrap();
            }
            drop(tx);
            let outgoing = tokio_stream::wrappers::UnboundedReceiverStream::new(rx);
            let reply = call_client_streaming(
                channel,
                method,
                outgoing,
                Vec::new(),
                Some(Duration::from_secs(5)),
            )
            .await
            .expect("reply");
            assert_eq!(
                reply
                    .get_field_by_name("total")
                    .and_then(|value| value.as_i32()),
                Some(3)
            );
            server.abort();
        });
    }

    #[test]
    fn echoes_bidi_stream_messages_end_to_end() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            use prost_reflect::DynamicMessage;
            use std::pin::Pin;
            use std::task::{Context, Poll};
            use tonic::codegen::{Service, http};
            use tonic::transport::Server;

            use crate::grpc::codec::DynamicCodec;
            use crate::grpc::target::{connect, parse_target};

            #[derive(Clone)]
            struct TestChat {
                method: MethodDescriptor,
            }

            impl tonic::server::NamedService for TestChat {
                const NAME: &'static str = "demo.Chat";
            }

            struct EchoChat;

            impl tonic::server::StreamingService<DynamicMessage> for EchoChat {
                type Response = DynamicMessage;
                type ResponseStream = tonic::Streaming<DynamicMessage>;
                type Future = Pin<
                    Box<
                        dyn std::future::Future<
                                Output = Result<tonic::Response<Self::ResponseStream>, Status>,
                            > + Send,
                    >,
                >;

                fn call(
                    &mut self,
                    request: tonic::Request<tonic::Streaming<DynamicMessage>>,
                ) -> Self::Future {
                    Box::pin(async move { Ok(tonic::Response::new(request.into_inner())) })
                }
            }

            impl Service<http::Request<tonic::body::Body>> for TestChat {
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
                        Ok(grpc.streaming(EchoChat, request).await)
                    })
                }
            }

            let source = r#"
syntax = "proto3";
package demo;
service Chat { rpc Talk(stream ChatMessage) returns (stream ChatMessage); }
message ChatMessage { string text = 1; }
"#;
            let model = crate::proto::analyze(source, None, &[])
                .model
                .expect("model");
            let method = model
                .pool
                .get_service_by_name("demo.Chat")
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
                    .add_service(TestChat {
                        method: server_method,
                    })
                    .serve_with_incoming(incoming)
                    .await
            });

            let target = parse_target(&format!("http://{address}")).unwrap();
            let channel = connect(&target).await.unwrap();
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            let outgoing = tokio_stream::wrappers::UnboundedReceiverStream::new(rx);
            let mut inbound = call_streaming(
                channel,
                method.clone(),
                outgoing,
                Vec::new(),
                Some(Duration::from_secs(5)),
            )
            .await
            .expect("stream");
            for text in ["one", "two"] {
                let message = crate::proto::message_from_json(
                    method.input(),
                    &format!(r#"{{"text":"{text}"}}"#),
                )
                .unwrap();
                tx.send(message).unwrap();
            }
            drop(tx);
            let mut echoed = Vec::new();
            while let Some(message) = inbound.message().await.unwrap() {
                echoed.push(
                    message
                        .get_field_by_name("text")
                        .and_then(|value| value.as_str().map(str::to_string))
                        .unwrap_or_default(),
                );
            }
            assert_eq!(echoed, vec!["one", "two"]);
            server.abort();
        });
    }

    #[test]
    fn metadata_map_lowercases_keys_and_preserves_duplicates() {
        let map = metadata_map(&[
            ("Authorization".to_string(), "Bearer tok".to_string()),
            ("X-Custom".to_string(), "one".to_string()),
            ("x-custom".to_string(), "two".to_string()),
        ])
        .expect("valid metadata");
        assert_eq!(
            map.get("authorization").and_then(|v| v.to_str().ok()),
            Some("Bearer tok")
        );
        let values: Vec<_> = map
            .get_all("x-custom")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .collect();
        assert_eq!(values, vec!["one", "two"]);
    }
}
