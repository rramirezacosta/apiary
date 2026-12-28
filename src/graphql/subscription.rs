//! Minimal `graphql-transport-ws` client conversation over a WebSocket stream.

use std::time::Duration;

use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream,
    tungstenite::{
        Message,
        client::IntoClientRequest as _,
        http::{HeaderName, HeaderValue, Request, header::SEC_WEBSOCKET_PROTOCOL},
        protocol::frame::coding::CloseCode,
    },
};

const CONNECTION_ACK_TIMEOUT: Duration = Duration::from_secs(15);

/// Installs a rustls crypto provider when the process has none. Several
/// dependencies enable different providers, so rustls cannot choose
/// automatically; TLS handshakes would otherwise panic on the first `wss://` or `grpcs://`.
#[allow(deprecated)] // The ring provider is still the one enabled for this build.
pub(crate) fn ensure_tls_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// Connects a WebSocket request, installing the TLS provider first.
pub async fn connect(
    request: Request<()>,
) -> Result<
    (
        WebSocketStream<MaybeTlsStream<TcpStream>>,
        tokio_tungstenite::tungstenite::http::Response<Option<Vec<u8>>>,
    ),
    tokio_tungstenite::tungstenite::Error,
> {
    ensure_tls_provider();
    tokio_tungstenite::connect_async(request).await
}

/// Builds the WebSocket handshake for a GraphQL subscription endpoint,
/// including caller-supplied headers and both modern and legacy subprotocols.
pub fn handshake_request(url: &str, headers: &[(String, String)]) -> Result<Request<()>, String> {
    let mut request = url
        .into_client_request()
        .map_err(|error| format!("Invalid WebSocket URL: {error}"))?;
    for (name, value) in headers {
        let (Ok(name), Ok(value)) = (name.parse::<HeaderName>(), HeaderValue::from_str(value))
        else {
            continue;
        };
        request.headers_mut().append(name, value);
    }
    request.headers_mut().insert(
        SEC_WEBSOCKET_PROTOCOL,
        HeaderValue::from_static("graphql-transport-ws, graphql-ws"),
    );
    Ok(request)
}

/// What happened during a subscription, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum SubscriptionEvent {
    /// The connection was acknowledged and the subscription was sent.
    Started,
    /// One `next` message with the server payload.
    Next { id: Option<String>, data: Value },
    /// The server completed the subscription.
    Completed,
    /// The subscription could not start or ended with an error.
    Failed(String),
}

/// WebSocket sub-protocol used by a GraphQL endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubscriptionProtocol {
    /// The modern `graphql-transport-ws` protocol.
    TransportWs,
    /// The legacy `graphql-ws` (subscriptions-transport-ws) protocol.
    LegacyWs,
}

/// Picks the protocol the server accepted during the handshake. Both are
/// offered, modern first, so the server's selection decides.
pub fn protocol_from_response<B>(
    response: &tokio_tungstenite::tungstenite::http::Response<B>,
) -> SubscriptionProtocol {
    match response
        .headers()
        .get("sec-websocket-protocol")
        .and_then(|value| value.to_str().ok())
    {
        Some(protocol) if protocol.eq_ignore_ascii_case("graphql-ws") => {
            SubscriptionProtocol::LegacyWs
        }
        _ => SubscriptionProtocol::TransportWs,
    }
}

/// Runs the `graphql-transport-ws` conversation on an established socket:
/// `connection_init` → `connection_ack` → `subscribe` → `next`* → `complete`.
/// Ping/pong messages are answered transparently.
pub async fn run_subscription<S>(
    socket: &mut S,
    payload: Value,
    protocol: SubscriptionProtocol,
    on_event: impl FnMut(SubscriptionEvent),
) where
    S: futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error>
        + futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>>
        + Unpin,
{
    match protocol {
        SubscriptionProtocol::TransportWs => run_transport_ws(socket, payload, on_event).await,
        SubscriptionProtocol::LegacyWs => run_legacy_ws(socket, payload, on_event).await,
    }
}

async fn run_transport_ws<S>(
    socket: &mut S,
    payload: Value,
    mut on_event: impl FnMut(SubscriptionEvent),
) where
    S: futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error>
        + futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>>
        + Unpin,
{
    if socket
        .send(Message::Text(
            json!({ "type": "connection_init" }).to_string().into(),
        ))
        .await
        .is_err()
    {
        on_event(SubscriptionEvent::Failed(
            "Could not send `connection_init`".to_string(),
        ));
        return;
    }
    let ack_deadline = tokio::time::Instant::now() + CONNECTION_ACK_TIMEOUT;
    loop {
        let next_message = match tokio::time::timeout_at(ack_deadline, socket.next()).await {
            Ok(message) => message,
            Err(_) => {
                on_event(SubscriptionEvent::Failed(
                    "Timed out waiting for GraphQL `connection_ack`".to_string(),
                ));
                return;
            }
        };
        match next_message {
            Some(Ok(Message::Text(text))) => {
                let value: Value = serde_json::from_str(text.as_str()).unwrap_or_default();
                match value.get("type").and_then(Value::as_str) {
                    Some("connection_ack") => break,
                    Some("ping") => {
                        let _ = socket
                            .send(Message::Text(json!({ "type": "pong" }).to_string().into()))
                            .await;
                    }
                    Some("error" | "connection_error") => {
                        on_event(SubscriptionEvent::Failed(format!(
                            "GraphQL connection error: {}",
                            value.get("payload").cloned().unwrap_or_default()
                        )));
                        return;
                    }
                    _ => {}
                }
            }
            Some(Ok(Message::Ping(payload))) => {
                let _ = socket.send(Message::Pong(payload)).await;
            }
            Some(Ok(Message::Close(_))) | None => {
                on_event(SubscriptionEvent::Failed(
                    "WebSocket closed before the connection was acknowledged".to_string(),
                ));
                return;
            }
            Some(Err(error)) => {
                on_event(SubscriptionEvent::Failed(format!(
                    "WebSocket error: {error}"
                )));
                return;
            }
            _ => {}
        }
    }
    on_event(SubscriptionEvent::Started);
    if socket
        .send(Message::Text(
            json!({ "id": "1", "type": "subscribe", "payload": payload })
                .to_string()
                .into(),
        ))
        .await
        .is_err()
    {
        on_event(SubscriptionEvent::Failed(
            "Could not send the subscription".to_string(),
        ));
        return;
    }
    while let Some(message) = socket.next().await {
        match message {
            Ok(Message::Text(text)) => {
                let value: Value = serde_json::from_str(text.as_str()).unwrap_or_default();
                match value.get("type").and_then(Value::as_str) {
                    Some("next") => on_event(SubscriptionEvent::Next {
                        id: value.get("id").and_then(Value::as_str).map(str::to_string),
                        data: value.get("payload").cloned().unwrap_or_default(),
                    }),
                    Some("error") => {
                        on_event(SubscriptionEvent::Failed(format!(
                            "GraphQL subscription error: {}",
                            value.get("payload").cloned().unwrap_or_default()
                        )));
                        return;
                    }
                    Some("complete") => {
                        on_event(SubscriptionEvent::Completed);
                        return;
                    }
                    Some("ping") => {
                        let _ = socket
                            .send(Message::Text(json!({ "type": "pong" }).to_string().into()))
                            .await;
                    }
                    _ => {}
                }
            }
            Ok(Message::Ping(payload)) => {
                let _ = socket.send(Message::Pong(payload)).await;
            }
            Ok(Message::Close(Some(frame)))
                if !matches!(frame.code, CloseCode::Normal | CloseCode::Away) =>
            {
                let reason = if frame.reason.is_empty() {
                    format!("WebSocket closed ({})", frame.code)
                } else {
                    format!("WebSocket closed ({}): {}", frame.code, frame.reason)
                };
                on_event(SubscriptionEvent::Failed(reason));
                return;
            }
            Ok(Message::Close(_)) => break,
            Err(error) => {
                on_event(SubscriptionEvent::Failed(format!(
                    "WebSocket error: {error}"
                )));
                return;
            }
            _ => {}
        }
    }
    on_event(SubscriptionEvent::Completed);
}

async fn run_legacy_ws<S>(
    socket: &mut S,
    payload: Value,
    mut on_event: impl FnMut(SubscriptionEvent),
) where
    S: futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error>
        + futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>>
        + Unpin,
{
    if socket
        .send(Message::Text(
            json!({ "type": "connection_init", "payload": {} })
                .to_string()
                .into(),
        ))
        .await
        .is_err()
    {
        on_event(SubscriptionEvent::Failed(
            "Could not send `connection_init`".to_string(),
        ));
        return;
    }
    let ack_deadline = tokio::time::Instant::now() + CONNECTION_ACK_TIMEOUT;
    loop {
        let next_message = match tokio::time::timeout_at(ack_deadline, socket.next()).await {
            Ok(message) => message,
            Err(_) => {
                on_event(SubscriptionEvent::Failed(
                    "Timed out waiting for GraphQL `connection_ack`".to_string(),
                ));
                return;
            }
        };
        match next_message {
            Some(Ok(Message::Text(text))) => {
                let value: Value = serde_json::from_str(text.as_str()).unwrap_or_default();
                match value.get("type").and_then(Value::as_str) {
                    Some("connection_ack") => break,
                    Some("ka") => {}
                    Some("connection_error" | "error") => {
                        on_event(SubscriptionEvent::Failed(format!(
                            "GraphQL connection error: {}",
                            value.get("payload").cloned().unwrap_or_default()
                        )));
                        return;
                    }
                    _ => {}
                }
            }
            Some(Ok(Message::Ping(payload))) => {
                let _ = socket.send(Message::Pong(payload)).await;
            }
            Some(Ok(Message::Close(_))) | None => {
                on_event(SubscriptionEvent::Failed(
                    "WebSocket closed before the connection was acknowledged".to_string(),
                ));
                return;
            }
            Some(Err(error)) => {
                on_event(SubscriptionEvent::Failed(format!(
                    "WebSocket error: {error}"
                )));
                return;
            }
            _ => {}
        }
    }
    on_event(SubscriptionEvent::Started);
    if socket
        .send(Message::Text(
            json!({ "id": "1", "type": "start", "payload": payload })
                .to_string()
                .into(),
        ))
        .await
        .is_err()
    {
        on_event(SubscriptionEvent::Failed(
            "Could not send the subscription".to_string(),
        ));
        return;
    }
    while let Some(message) = socket.next().await {
        match message {
            Ok(Message::Text(text)) => {
                let value: Value = serde_json::from_str(text.as_str()).unwrap_or_default();
                match value.get("type").and_then(Value::as_str) {
                    Some("data") => on_event(SubscriptionEvent::Next {
                        id: value.get("id").and_then(Value::as_str).map(str::to_string),
                        data: value.get("payload").cloned().unwrap_or_default(),
                    }),
                    Some("error") => {
                        on_event(SubscriptionEvent::Failed(format!(
                            "GraphQL subscription error: {}",
                            value.get("payload").cloned().unwrap_or_default()
                        )));
                        return;
                    }
                    Some("complete") => {
                        on_event(SubscriptionEvent::Completed);
                        return;
                    }
                    Some("ka") => {}
                    _ => {}
                }
            }
            Ok(Message::Ping(payload)) => {
                let _ = socket.send(Message::Pong(payload)).await;
            }
            Ok(Message::Close(Some(frame)))
                if !matches!(frame.code, CloseCode::Normal | CloseCode::Away) =>
            {
                let reason = if frame.reason.is_empty() {
                    format!("WebSocket closed ({})", frame.code)
                } else {
                    format!("WebSocket closed ({}): {}", frame.code, frame.reason)
                };
                on_event(SubscriptionEvent::Failed(reason));
                return;
            }
            Ok(Message::Close(_)) => break,
            Err(error) => {
                on_event(SubscriptionEvent::Failed(format!(
                    "WebSocket error: {error}"
                )));
                return;
            }
            _ => {}
        }
    }
    on_event(SubscriptionEvent::Completed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_tungstenite::{WebSocketStream, tungstenite::protocol::Role};

    #[test]
    fn speaks_graphql_transport_ws() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let (client_io, server_io) = tokio::io::duplex(8192);
            let mut client = WebSocketStream::from_raw_socket(client_io, Role::Client, None).await;
            let mut server = WebSocketStream::from_raw_socket(server_io, Role::Server, None).await;
            let server_task = tokio::spawn(async move {
                let init = server.next().await.unwrap().unwrap();
                assert!(init.to_text().unwrap().contains("connection_init"));
                server
                    .send(Message::Text(
                        json!({ "type": "connection_ack" }).to_string().into(),
                    ))
                    .await
                    .unwrap();
                let subscribe = server.next().await.unwrap().unwrap();
                let value: Value = serde_json::from_str(subscribe.to_text().unwrap()).unwrap();
                assert_eq!(value["type"], "subscribe");
                assert_eq!(value["payload"]["query"], "{ ticks }");
                server
                    .send(Message::Ping(bytes::Bytes::new()))
                    .await
                    .unwrap();
                assert!(matches!(
                    server.next().await.unwrap().unwrap(),
                    Message::Pong(_)
                ));
                server
                    .send(Message::Text(
                        json!({ "id": "1", "type": "next", "payload": { "data": { "ticks": 1 } } })
                            .to_string()
                            .into(),
                    ))
                    .await
                    .unwrap();
                server
                    .send(Message::Text(
                        json!({ "id": "1", "type": "complete" }).to_string().into(),
                    ))
                    .await
                    .unwrap();
            });
            let mut events = Vec::new();
            run_subscription(
                &mut client,
                json!({ "query": "{ ticks }" }),
                SubscriptionProtocol::TransportWs,
                |event| events.push(event),
            )
            .await;
            server_task.await.unwrap();
            assert_eq!(events[0], SubscriptionEvent::Started);
            assert!(events.iter().any(|event| matches!(
                event,
                SubscriptionEvent::Next { data, .. } if data["data"]["ticks"] == 1
            )));
            assert_eq!(events.last(), Some(&SubscriptionEvent::Completed));
        });
    }

    #[test]
    fn subscribes_against_a_real_websocket_server() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind");
            let address = listener.local_addr().expect("address");
            let server = tokio::spawn(async move {
                use tokio_tungstenite::tungstenite::handshake::server::{
                    Request as HandshakeRequest, Response,
                };
                let (stream, _) = listener.accept().await.expect("accept");
                let callback = |request: &HandshakeRequest, mut response: Response| {
                    assert_eq!(
                        request
                            .headers()
                            .get("sec-websocket-protocol")
                            .and_then(|value| value.to_str().ok()),
                        Some("graphql-transport-ws, graphql-ws")
                    );
                    assert_eq!(
                        request
                            .headers()
                            .get("x-api-key")
                            .and_then(|value| value.to_str().ok()),
                        Some("secret")
                    );
                    response.headers_mut().insert(
                        "sec-websocket-protocol",
                        HeaderValue::from_static("graphql-transport-ws"),
                    );
                    Ok(response)
                };
                let mut socket = tokio_tungstenite::accept_hdr_async(stream, callback)
                    .await
                    .expect("handshake");
                let init = socket.next().await.unwrap().unwrap();
                assert!(init.to_text().unwrap().contains("connection_init"));
                socket
                    .send(Message::Text(
                        json!({ "type": "connection_ack" }).to_string().into(),
                    ))
                    .await
                    .unwrap();
                let subscribe = socket.next().await.unwrap().unwrap();
                let value: Value = serde_json::from_str(subscribe.to_text().unwrap()).unwrap();
                assert_eq!(value["type"], "subscribe");
                assert_eq!(value["payload"]["query"], "subscription { ticks }");
                for tick in 1..=2 {
                    socket
                        .send(Message::Text(
                            json!({
                                "id": "1",
                                "type": "next",
                                "payload": { "data": { "ticks": tick } },
                            })
                            .to_string()
                            .into(),
                        ))
                        .await
                        .unwrap();
                }
                socket
                    .send(Message::Text(
                        json!({ "id": "1", "type": "complete" }).to_string().into(),
                    ))
                    .await
                    .unwrap();
            });
            let request = handshake_request(
                &format!("ws://{address}/graphql"),
                &[("x-api-key".to_string(), "secret".to_string())],
            )
            .expect("handshake request");
            let (mut client, _) = tokio_tungstenite::connect_async(request)
                .await
                .expect("connect");
            let mut events = Vec::new();
            run_subscription(
                &mut client,
                json!({ "query": "subscription { ticks }" }),
                SubscriptionProtocol::TransportWs,
                |event| events.push(event),
            )
            .await;
            server.await.expect("server");
            assert_eq!(events[0], SubscriptionEvent::Started);
            let ticks = events
                .iter()
                .filter_map(|event| match event {
                    SubscriptionEvent::Next { data, .. } => data["data"]["ticks"].as_u64(),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(ticks, vec![1, 2]);
            assert_eq!(events.last(), Some(&SubscriptionEvent::Completed));
        });
    }

    #[test]
    fn speaks_the_legacy_graphql_ws_protocol() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let (client_io, server_io) = tokio::io::duplex(8192);
            let mut client = WebSocketStream::from_raw_socket(client_io, Role::Client, None).await;
            let mut server = WebSocketStream::from_raw_socket(server_io, Role::Server, None).await;
            let server_task = tokio::spawn(async move {
                let init = server.next().await.unwrap().unwrap();
                assert!(init.to_text().unwrap().contains("connection_init"));
                server
                    .send(Message::Text(
                        json!({ "type": "connection_ack" }).to_string().into(),
                    ))
                    .await
                    .unwrap();
                server
                    .send(Message::Text(json!({ "type": "ka" }).to_string().into()))
                    .await
                    .unwrap();
                let start = server.next().await.unwrap().unwrap();
                let value: Value = serde_json::from_str(start.to_text().unwrap()).unwrap();
                assert_eq!(value["type"], "start");
                assert_eq!(value["payload"]["query"], "{ ticks }");
                server
                    .send(Message::Text(
                        json!({ "id": "1", "type": "data", "payload": { "data": { "ticks": 7 } } })
                            .to_string()
                            .into(),
                    ))
                    .await
                    .unwrap();
                server
                    .send(Message::Text(
                        json!({ "id": "1", "type": "complete" }).to_string().into(),
                    ))
                    .await
                    .unwrap();
            });
            let mut events = Vec::new();
            run_subscription(
                &mut client,
                json!({ "query": "{ ticks }" }),
                SubscriptionProtocol::LegacyWs,
                |event| events.push(event),
            )
            .await;
            server_task.await.unwrap();
            assert!(events.iter().any(|event| matches!(
                event,
                SubscriptionEvent::Next { data, .. } if data["data"]["ticks"] == 7
            )));
            assert_eq!(events.last(), Some(&SubscriptionEvent::Completed));
        });
    }

    #[test]
    fn selects_the_protocol_from_the_handshake() {
        let mut response = tokio_tungstenite::tungstenite::http::Response::new(());
        assert_eq!(
            protocol_from_response(&response),
            SubscriptionProtocol::TransportWs
        );
        response
            .headers_mut()
            .insert("sec-websocket-protocol", "graphql-ws".parse().unwrap());
        assert_eq!(
            protocol_from_response(&response),
            SubscriptionProtocol::LegacyWs
        );
    }

    /// Opt-in check against a real endpoint:
    /// `APIARY_GRAPHQL_WS_URL=wss://… cargo test -- --ignored live_websocket_endpoint`
    #[test]
    #[ignore = "requires APIARY_GRAPHQL_WS_URL"]
    fn live_websocket_endpoint() {
        let Ok(url) = std::env::var("APIARY_GRAPHQL_WS_URL") else {
            return;
        };
        let query = std::env::var("APIARY_GRAPHQL_WS_QUERY")
            .unwrap_or_else(|_| "subscription { __typename }".to_string());
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(async move {
            let request = handshake_request(&url, &[]).expect("request");
            let (mut socket, response) = connect(request).await.expect("connect");
            let protocol = match std::env::var("APIARY_GRAPHQL_WS_PROTOCOL").as_deref() {
                Ok("legacy") => SubscriptionProtocol::LegacyWs,
                Ok("modern") => SubscriptionProtocol::TransportWs,
                _ => protocol_from_response(&response),
            };
            let mut events = Vec::new();
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(15),
                run_subscription(&mut socket, json!({ "query": query }), protocol, |event| {
                    events.push(event)
                }),
            )
            .await;
            assert!(
                !events.is_empty(),
                "no events received from the live endpoint"
            );
            assert_eq!(events[0], SubscriptionEvent::Started);
        });
    }

    #[test]
    fn reports_connection_errors() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let (client_io, server_io) = tokio::io::duplex(8192);
            let mut client = WebSocketStream::from_raw_socket(client_io, Role::Client, None).await;
            let mut server = WebSocketStream::from_raw_socket(server_io, Role::Server, None).await;
            let server_task = tokio::spawn(async move {
                let _ = server.next().await;
                server
                    .send(Message::Text(
                        json!({ "type": "error", "payload": { "message": "unauthorized" } })
                            .to_string()
                            .into(),
                    ))
                    .await
                    .unwrap();
            });
            let mut events = Vec::new();
            run_subscription(
                &mut client,
                json!({ "query": "{ ticks }" }),
                SubscriptionProtocol::TransportWs,
                |event| events.push(event),
            )
            .await;
            server_task.await.unwrap();
            assert!(matches!(
                events.as_slice(),
                [SubscriptionEvent::Failed(message)] if message.contains("unauthorized")
            ));
        });
    }

    #[test]
    fn reports_legacy_connection_error() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let (client_io, server_io) = tokio::io::duplex(8192);
            let mut client = WebSocketStream::from_raw_socket(client_io, Role::Client, None).await;
            let mut server = WebSocketStream::from_raw_socket(server_io, Role::Server, None).await;
            let server_task = tokio::spawn(async move {
                let _ = server.next().await;
                server
                    .send(Message::Text(
                        json!({ "type": "connection_error", "payload": { "message": "denied" } })
                            .to_string()
                            .into(),
                    ))
                    .await
                    .unwrap();
            });
            let mut events = Vec::new();
            run_subscription(
                &mut client,
                json!({ "query": "{ ticks }" }),
                SubscriptionProtocol::LegacyWs,
                |event| events.push(event),
            )
            .await;
            server_task.await.unwrap();
            assert!(matches!(
                events.as_slice(),
                [SubscriptionEvent::Failed(message)] if message.contains("denied")
            ));
        });
    }
}
