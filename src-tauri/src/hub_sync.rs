/*
 * Account sync's calls to the hub (specs/account-sync.md, ASYNC-DOC): the page's sync client (src/data/cloud-sync)
 * asks here. The hub's app API (`<hub>/app/v1/sync`) answers no browser origin, and the session's token stays in
 * Rust (REQ-HSI-004): the request goes out with the hub sign-in's token, refreshed when due. Sync never uses the
 * token pasted in Settings (REQ-ASYNC-001): no session, no call.
 */
use opentrader_core::net::SharedClient;
use reqwest::{Method, Response};
use serde::Serialize;
use std::time::Duration;

static CLIENT: SharedClient = SharedClient::new(|b| b.connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(60)));

/// The hub's answer as the page reads it: the status, the body and the wait a refusal asks for.
#[derive(Debug, Serialize, specta::Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HubSyncAnswer {
    pub status: u16,
    pub body: String,
    pub retry_after: Option<String>,
}

/// The hub's sync routes only (SYNC-DOC): this command is no way to the rest of the hub.
fn sync_path(path: &str) -> bool {
    let (route, query) = path.split_once('?').unwrap_or((path, ""));
    match route {
        "/app/v1/sync" => query.is_empty() || (query.starts_with("since=") && query[6..].bytes().all(|b| b.is_ascii_digit())),
        "/app/v1/sync/state" => query.is_empty(),
        _ => false,
    }
}

fn method_of(method: &str, path: &str) -> Option<Method> {
    let m = match method {
        "GET" => Method::GET,
        "POST" => Method::POST,
        "DELETE" => Method::DELETE,
        _ => return None,
    };
    (m == Method::GET || !path.contains('?') && !path.ends_with("/state")).then_some(m)
}

async fn answer(resp: Response) -> Result<HubSyncAnswer, String> {
    let status = resp.status().as_u16();
    let retry_after = resp.headers().get(reqwest::header::RETRY_AFTER).and_then(|v| v.to_str().ok()).map(str::to_string);
    let body = resp.text().await.map_err(|_| "unreachable".to_string())?;
    Ok(HubSyncAnswer { status, body, retry_after })
}

/// A sync request to the hub at `address` with the session's token. Errors: `not_configured` (no session for that
/// hub), `session_ended` (the hub ended it: the app is signed out), `unreachable`, `bad_request` (not a sync route).
#[tauri::command]
#[specta::specta]
pub async fn hub_sync_call(address: String, method: String, path: String, body: Option<String>) -> Result<HubSyncAnswer, String> {
    let address = crate::hub::checked_address(&address).ok_or("not_configured")?;
    let m = method_of(&method, &path).filter(|_| sync_path(&path)).ok_or("bad_request")?;
    let url = format!("{address}{path}");
    let sent = crate::hub_session::send(&address, None, |t| {
        let b = CLIENT.get().request(m.clone(), &url).bearer_auth(t);
        match &body {
            Some(json) => b.header(reqwest::header::CONTENT_TYPE, "application/json").body(json.clone()),
            None => b,
        }
    })
    .await;
    match sent {
        Ok(resp) => answer(resp).await,
        Err(crate::hub_session::SendError::NotConfigured) => Err("not_configured".into()),
        Err(crate::hub_session::SendError::Ended) => Err("session_ended".into()),
        Err(crate::hub_session::SendError::Unreachable) => Err("unreachable".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // specs/account-sync.md REQ-ASYNC-001: the command reaches the sync routes and nothing else of the hub
    #[test]
    fn only_the_sync_routes() {
        for ok in ["/app/v1/sync", "/app/v1/sync?since=0", "/app/v1/sync?since=1234", "/app/v1/sync/state"] {
            assert!(sync_path(ok), "{ok}");
        }
        for no in ["/app/v1/syncx", "/v1/bars", "/app/v1/sync?since=1&x=2", "/app/v1/sync/../admin", "/app/v1/sync/state?x", "/community/x"] {
            assert!(!sync_path(no), "{no}");
        }
        assert_eq!(method_of("POST", "/app/v1/sync"), Some(Method::POST));
        assert_eq!(method_of("DELETE", "/app/v1/sync"), Some(Method::DELETE));
        assert_eq!(method_of("POST", "/app/v1/sync/state"), None);
        assert_eq!(method_of("PUT", "/app/v1/sync"), None);
    }

    // REQ-ASYNC-014.A1: a refusal's status, body and Retry-After reach the page
    #[tokio::test]
    async fn the_answer_keeps_status_body_and_wait() {
        use axum::{http::StatusCode, response::IntoResponse, routing::post, Router};
        let app = Router::new().route(
            "/app/v1/sync",
            post(|| async { (StatusCode::TOO_MANY_REQUESTS, [("retry-after", "3600")], r#"{"code":"RATE_LIMITED","error":"x","ref":"r"}"#).into_response() }),
        );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://127.0.0.1:{}/app/v1/sync", l.local_addr().unwrap().port());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        let resp = reqwest::Client::new().post(url).send().await.unwrap();
        let a = answer(resp).await.unwrap();
        assert_eq!(a, HubSyncAnswer { status: 429, body: r#"{"code":"RATE_LIMITED","error":"x","ref":"r"}"#.into(), retry_after: Some("3600".into()) });
    }
}
