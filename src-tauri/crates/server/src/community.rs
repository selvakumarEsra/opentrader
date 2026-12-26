/*
 * The browser version's Community (specs/hub-community.md REQ-COMC-002, REQ-COMC-007): the page holds no hub token,
 * so it sends its community calls, picture and file loads and live rooms here, and this server forwards them to the
 * hub's community base with the signed-in user's token (hub_auth.rs keeps and refreshes it).
 *
 *   ANY /api/community/<path>               the hub's `/community/<path>`; 401 without a session (nothing sent)
 *   GET /api/community/posts/<id>/live      a WebSocket: the hub's live room, whose first message (the auth with the
 *                                           user's token) is sent from here; then the hub's messages are passed on
 */
use crate::hub_auth::{HubAuth, SendError};
use axum::body::{Body, Bytes};
use axum::extract::ws::{CloseFrame, Message as PageMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use opentrader_core::net::SharedClient;
use std::sync::Arc;
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message as HubMessage;

static CLIENT: SharedClient = SharedClient::new(|b| b.connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(60)));

pub fn router(hub: &Arc<HubAuth>) -> Router {
    Router::new()
        .route("/api/community/posts/{id}/live", get(live))
        .route("/api/community/{*path}", any(forward))
        .with_state(hub.clone())
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(serde_json::json!({"error": message, "code": code}))).into_response()
}

/// A community call of the page, made with the user's token (REQ-COMC-002.A5).
async fn forward(State(h): State<Arc<HubAuth>>, Path(path): Path<String>, method: Method, headers: HeaderMap, Query(q): Query<Vec<(String, String)>>, body: Bytes) -> Response {
    if !h.origin_ok(&headers) {
        return error(StatusCode::FORBIDDEN, "forbidden", "origin not allowed");
    }
    if path.contains("..") || path.starts_with("bot/") {
        return error(StatusCode::NOT_FOUND, "not_found", "Not found.");
    }
    let url = format!("{}/community/{path}", h.hub_url());
    let content_type = headers.get(header::CONTENT_TYPE).cloned();
    let sent = h
        .send(&headers, |t| {
            let mut b = CLIENT.get().request(method.clone(), &url).query(&q).bearer_auth(t).body(body.clone());
            if let Some(ct) = &content_type {
                b = b.header(header::CONTENT_TYPE, ct);
            }
            b
        })
        .await;
    let resp = match sent {
        Ok(r) => r,
        Err(SendError::NoSession) | Err(SendError::Ended) => {
            return error(StatusCode::UNAUTHORIZED, "missing_token", "Sign in to the market data hub to use the Community.")
        }
        Err(SendError::Unreachable) => return error(StatusCode::BAD_GATEWAY, "upstream_error", "The market data hub is not reachable."),
    };
    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let ct = resp.headers().get(header::CONTENT_TYPE).cloned();
    let Ok(bytes) = resp.bytes().await else {
        return error(StatusCode::BAD_GATEWAY, "upstream_error", "The market data hub is not reachable.");
    };
    let mut r = Response::new(Body::from(bytes));
    *r.status_mut() = status;
    if let Some(ct) = ct {
        r.headers_mut().insert(header::CONTENT_TYPE, ct);
    }
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    r
}

/// A post's live room for the page (REQ-COMC-007): the hub's room, signed in from here.
async fn live(State(h): State<Arc<HubAuth>>, Path(id): Path<String>, headers: HeaderMap, ws: WebSocketUpgrade) -> Response {
    if !h.origin_ok(&headers) {
        return error(StatusCode::FORBIDDEN, "forbidden", "origin not allowed");
    }
    if id.is_empty() || !id.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()) {
        return error(StatusCode::NOT_FOUND, "not_found", "Not found.");
    }
    let Some(token) = h.bearer(&headers).await else {
        return error(StatusCode::UNAUTHORIZED, "missing_token", "Sign in to the market data hub to use the Community.");
    };
    let url = format!("{}/community/posts/{id}/live", h.hub_url().replacen("http", "ws", 1));
    ws.on_upgrade(move |page| relay(page, url, token))
}

async fn relay(page: WebSocket, url: String, token: String) {
    let Ok((hub, _)) = tokio_tungstenite::connect_async(url.as_str()).await else { return };
    let (mut to_hub, mut from_hub) = hub.split();
    let auth = serde_json::json!({"type": "auth", "token": token}).to_string();
    if to_hub.send(HubMessage::Text(auth)).await.is_err() {
        return;
    }
    let (mut to_page, mut from_page) = page.split();
    // The hub's close, passed on: its application codes (4401: session ended or no community:rw) and reason.
    let mut close: Option<CloseFrame> = None;
    loop {
        tokio::select! {
            m = from_hub.next() => match m {
                Some(Ok(HubMessage::Text(t))) => {
                    if to_page.send(PageMessage::Text(t.into())).await.is_err() {
                        break;
                    }
                }
                Some(Ok(HubMessage::Close(frame))) => {
                    close = frame.map(|f| CloseFrame { code: u16::from(f.code), reason: f.reason.into_owned().into() });
                    break;
                }
                Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
            // The page sends nothing (the auth is sent from here); its close ends the room.
            m = from_page.next() => match m {
                Some(Ok(PageMessage::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
        }
    }
    let _ = to_hub.send(HubMessage::Close(None)).await;
    let _ = to_page.send(PageMessage::Close(close)).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::ws::WebSocketUpgrade as Upgrade;
    use axum::extract::Form;
    use axum::routing::post;
    use opentrader_core::sync::LockExt;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// A hub on this computer: the OAuth routes the sign-in needs, the community's feed and a live room.
    #[derive(Default)]
    struct Stub {
        addr: Mutex<String>,
        feed_auth: Mutex<Vec<String>>,
        room_auth: Mutex<Vec<String>>,
        refuse: Mutex<bool>,
    }

    async fn stub_hub() -> (String, Arc<Stub>) {
        let s = Arc::new(Stub::default());
        let app = Router::new()
            .route(
                "/.well-known/oauth-authorization-server",
                get(|State(s): State<Arc<Stub>>| async move {
                    let a = s.addr.locked().clone();
                    Json(serde_json::json!({"issuer": a, "authorization_endpoint": format!("{a}/oauth/authorize"),
                        "token_endpoint": format!("{a}/oauth/token"), "revocation_endpoint": format!("{a}/oauth/revoke")}))
                }),
            )
            .route(
                "/oauth/token",
                post(|Form(_f): Form<HashMap<String, String>>| async move {
                    Json(serde_json::json!({"access_token": "mdh_live_user", "refresh_token": "mdh_refresh_user", "token_type": "Bearer",
                        "expires_in": 3600, "scope": "rest:read community:rw web"}))
                }),
            )
            .route("/oauth/userinfo", get(|| async { Json(serde_json::json!({"sub": "7", "email": "asha@example.com", "name": "Asha"})) }))
            .route(
                "/community/feed",
                get(|State(s): State<Arc<Stub>>, headers: HeaderMap| async move {
                    s.feed_auth.locked().push(headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").to_string());
                    Json(serde_json::json!({"posts": [], "next_offset": null}))
                }),
            )
            .route(
                "/community/posts/{id}/live",
                get(|State(s): State<Arc<Stub>>, ws: Upgrade| async move {
                    ws.on_upgrade(move |mut sock| async move {
                        if let Some(Ok(PageMessage::Text(t))) = sock.recv().await {
                            s.room_auth.locked().push(t.to_string());
                        }
                        if *s.refuse.locked() {
                            let frame = CloseFrame { code: 4401, reason: "session ended".into() };
                            let _ = sock.send(PageMessage::Close(Some(frame))).await;
                            return;
                        }
                        let reply = serde_json::json!({"type": "comment", "comment": {"id": "c1", "body": "hi"}}).to_string();
                        let _ = sock.send(PageMessage::Text(reply.into())).await;
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    })
                }),
            )
            .with_state(s.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        *s.addr.locked() = addr.clone();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        (addr, s)
    }

    /// This server (sign-in and community routes) and a signed-in session cookie.
    async fn web(hub: &str) -> (String, String, reqwest::Client) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        let auth = HubAuth::new(hub, "opentrader-web", "https://app.hub.example", None, b"a session key of the tests, 32 bytes or more", crate::hub_auth::Lifetimes::default());
        let app = auth.router().merge(router(&auth));
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        let b = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        let start = b.get(format!("{origin}/hub-auth/start")).send().await.unwrap();
        let loc = start.headers()["location"].to_str().unwrap().to_string();
        let state = reqwest::Url::parse(&loc).unwrap().query_pairs().find(|(k, _)| k == "state").unwrap().1.into_owned();
        let r = b.get(format!("{origin}/auth/callback?code=c&state={state}")).send().await.unwrap();
        let cookie = r.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
        (origin, cookie, b)
    }

    // specs/hub-community.md REQ-COMC-002.A5
    #[tokio::test]
    async fn the_page_reaches_the_community_through_the_server() {
        let (hub, stub) = stub_hub().await;
        let (origin, cookie, b) = web(&hub).await;
        let r = b.get(format!("{origin}/api/community/feed?scope=all")).send().await.unwrap();
        assert_eq!(r.status(), 401);
        assert!(stub.feed_auth.locked().is_empty(), "nothing reaches the hub without a session");
        let r = b.get(format!("{origin}/api/community/feed?scope=all")).header("cookie", &cookie).send().await.unwrap();
        assert_eq!(r.status(), 200);
        assert!(!r.text().await.unwrap().contains("mdh_"));
        assert_eq!(*stub.feed_auth.locked(), ["Bearer mdh_live_user"]);
        // the posting API is the authors' own script's, not the page's
        let r = b.post(format!("{origin}/api/community/bot/communities/c:general/posts")).header("cookie", &cookie).send().await.unwrap();
        assert_eq!(r.status(), 404);
    }

    // REQ-COMC-007.A2 in the browser version: the server signs the room in, the page sends nothing
    #[tokio::test]
    async fn the_live_room_is_signed_in_by_the_server() {
        let (hub, stub) = stub_hub().await;
        let (origin, cookie, _b) = web(&hub).await;
        let ws_url = format!("{}/api/community/posts/abc123/live", origin.replacen("http", "ws", 1));
        // without a session: refused before any upgrade
        assert!(tokio_tungstenite::connect_async(ws_url.as_str()).await.is_err());
        let mut req = tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(ws_url.as_str()).unwrap();
        req.headers_mut().insert("cookie", cookie.parse().unwrap());
        let (mut page, _) = tokio_tungstenite::connect_async(req).await.unwrap();
        let m = tokio::time::timeout(Duration::from_secs(5), page.next()).await.unwrap().unwrap().unwrap();
        assert!(m.to_text().unwrap().contains("\"comment\""), "{m:?}");
        let auth = stub.room_auth.locked().clone();
        assert_eq!(auth.len(), 1);
        let v: serde_json::Value = serde_json::from_str(&auth[0]).unwrap();
        assert_eq!(v, serde_json::json!({"type": "auth", "token": "mdh_live_user"}));
    }

    // The hub's 4401 (session ended, no community:rw) reaches the page with its code and reason
    #[tokio::test]
    async fn the_hubs_close_code_reaches_the_page() {
        let (hub, stub) = stub_hub().await;
        *stub.refuse.locked() = true;
        let (origin, cookie, _b) = web(&hub).await;
        let ws_url = format!("{}/api/community/posts/abc123/live", origin.replacen("http", "ws", 1));
        let mut req = tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(ws_url.as_str()).unwrap();
        req.headers_mut().insert("cookie", cookie.parse().unwrap());
        let (mut page, _) = tokio_tungstenite::connect_async(req).await.unwrap();
        let m = tokio::time::timeout(Duration::from_secs(5), page.next()).await.unwrap().unwrap().unwrap();
        let HubMessage::Close(Some(f)) = m else { panic!("{m:?}") };
        assert_eq!(u16::from(f.code), 4401);
        assert_eq!(f.reason, "session ended");
    }
}
