//! Minimal `graphql-transport-ws` client conversation over a WebSocket stream.

use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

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

/// Runs the `graphql-transport-ws` conversation on an established socket:
/// `connection_init` → `connection_ack` → `subscribe` → `next`* → `complete`.
/// Ping/pong messages are answered transparently.
pub async fn run_subscription<S>(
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
    loop {
        match socket.next().await {
            Some(Ok(Message::Text(text))) => {
                let value: Value = serde_json::from_str(text.as_str()).unwrap_or_default();
                match value.get("type").and_then(Value::as_str) {
                    Some("connection_ack") => break,
                    Some("ping") => {
                        let _ = socket
                            .send(Message::Text(json!({ "type": "pong" }).to_string().into()))
                            .await;
                    }
                    Some("error") => {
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
            Ok(Message::Close(_)) | Err(_) => break,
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
            run_subscription(&mut client, json!({ "query": "{ ticks }" }), |event| {
                events.push(event)
            })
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
            run_subscription(&mut client, json!({ "query": "{ ticks }" }), |event| {
                events.push(event)
            })
            .await;
            server_task.await.unwrap();
            assert!(matches!(
                events.as_slice(),
                [SubscriptionEvent::Failed(message)] if message.contains("unauthorized")
            ));
        });
    }
}
