/*
 * The browser version's way to the hub's real-time stream (FORK specs/hub-live-stream.md REQ-HLS-001): the page
 * never holds a hub token, so this server opens `<hub>/market/v1/stream/rt` for the visitor's session and sends the
 * `auth` message itself, then relays the page's subscribe messages and the hub's frames.
 *
 *   GET /hub-stream/rt   WebSocket upgrade, same origin, with the session cookie; `401` without a session, `403`
 *                        without the `stream:rt` scope (the page then polls snapshots and opens no stream)
 *
 * An `auth` message from the page is dropped: the token is the session's. A renewed session token goes to the hub as
 * a new `auth` message on the open socket (REQ-HLS-004.A3). The hub's close code (4401, 4403) reaches the page.
 */
use crate::hub_auth::HubAuth;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use opentrader_core::data::market_stream::hub::stream_url;
use std::sync::Arc;
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message as Up;

/// How often the session's token is read again, to send a renewed one to the hub.
const RENEW_EVERY: Duration = Duration::from_secs(30);

pub async fn stream(State(h): State<Arc<HubAuth>>, headers: HeaderMap, ws: WebSocketUpgrade) -> Response {
    if !h.origin_ok(&headers) {
        return (StatusCode::FORBIDDEN, "origin not allowed").into_response();
    }
    let Some(session) = h.session(&headers) else {
        return (StatusCode::UNAUTHORIZED, "sign in to the market data hub").into_response();
    };
    if !session.has_scope("stream:rt") {
        return (StatusCode::FORBIDDEN, "real-time data is granted by the hub admin").into_response();
    }
    ws.on_upgrade(move |socket| relay(h, headers, socket, RENEW_EVERY))
}

fn auth_text(token: &str) -> String {
    serde_json::json!({ "op": "auth", "token": token }).to_string()
}

/// A message of the page that is not an `auth`.
fn relayed(text: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(text).map_or(true, |v| v.get("op").and_then(|o| o.as_str()) != Some("auth"))
}

async fn relay(h: Arc<HubAuth>, headers: HeaderMap, mut page: WebSocket, renew_every: Duration) {
    let close = |code: u16, reason: &str| Message::Close(Some(CloseFrame { code, reason: reason.to_string().into() }));
    let (Some(url), Some(mut sent)) = (stream_url(h.hub_url()), h.bearer(&headers).await) else {
        let _ = page.send(close(4401, "session ended")).await;
        return;
    };
    let mut up = match opentrader_core::net::connect_ws(&url).await {
        Ok(ws) => ws,
        Err(_) => {
            let _ = page.send(close(1011, "hub not reachable")).await;
            return;
        }
    };
    if up.send(Up::Text(auth_text(&sent))).await.is_err() {
        let _ = page.send(close(1011, "hub not reachable")).await;
        return;
    }
    let mut renew = tokio::time::interval_at(tokio::time::Instant::now() + renew_every, renew_every);
    loop {
        tokio::select! {
            msg = page.recv() => match msg {
                Some(Ok(Message::Text(t))) => {
                    if relayed(t.as_str()) && up.send(Up::Text(t.to_string())).await.is_err() {
                        break;
                    }
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => {
                    let _ = up.close(None).await;
                    break;
                }
                Some(Ok(_)) => {}
            },
            msg = up.next() => match msg {
                Some(Ok(Up::Text(t))) => {
                    if page.send(Message::Text(t.into())).await.is_err() {
                        let _ = up.close(None).await;
                        break;
                    }
                }
                Some(Ok(Up::Close(frame))) => {
                    let (code, reason) = frame.map_or((1000, String::new()), |f| (u16::from(f.code), f.reason.to_string()));
                    let _ = page.send(close(code, &reason)).await;
                    break;
                }
                None | Some(Err(_)) => {
                    let _ = page.send(close(1011, "hub connection lost")).await;
                    break;
                }
                Some(Ok(_)) => {}
            },
            _ = renew.tick() => {
                match h.bearer(&headers).await {
                    Some(t) if t != sent => {
                        if up.send(Up::Text(auth_text(&t))).await.is_err() {
                            break;
                        }
                        sent = t;
                    }
                    Some(_) => {}
                    None => {
                        let _ = up.close(None).await;
                        let _ = page.send(close(4401, "session ended")).await;
                        break;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_pages_auth_messages_are_dropped() {
        assert!(!super::relayed(r#"{"op":"auth","token":"x"}"#));
        assert!(super::relayed(r#"{"op":"subscribe","channels":["trade:NSE:RELIANCE"]}"#));
    }
}
