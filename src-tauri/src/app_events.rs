/*
 * Opt-in usage events to the owner's market data hub (specs/usage-events.md, USEC-DOC; the page queues and filters
 * them in src/data/analytics.ts). The backend posts the page's batch to `POST <hub>/v1/app-events` with the hub
 * session's access token only: a pasted hub token is never used for them (REQ-USEC-002.A2). The shared client
 * follows the proxy of Settings > Network. The answer is only the status and `Retry-After`: the page decides what
 * to do with it and never shows it.
 */
#[cfg(test)]
use crate::hub_session::Hub;
use crate::hub_session::SendError;
use opentrader_core::net::SharedClient;
use reqwest::{RequestBuilder, Response};
use serde::Serialize;
use std::future::Future;
use std::time::Duration;

static CLIENT: SharedClient = SharedClient::new(|b| b.connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(30)));

/// A batch is at most this (the hub's limit, REQ-USE-004).
const MAX_BODY: usize = 64 << 10;

/// The hub's answer to a batch: HTTP status (0 = not sent: signed out, unreachable or too large) and `Retry-After`.
#[derive(Serialize, specta::Type, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppEventsAnswer {
    pub status: u16,
    pub retry_after: Option<u32>,
}

const NOT_SENT: AppEventsAnswer = AppEventsAnswer { status: 0, retry_after: None };

/// Posts `body` with `send` (a hub request with the session's token, no pasted one).
async fn post<F, Fut>(address: &str, body: String, send: F) -> AppEventsAnswer
where
    F: FnOnce(Box<dyn Fn(&str) -> RequestBuilder + Send + Sync>) -> Fut,
    Fut: Future<Output = Result<Response, SendError>>,
{
    if body.len() > MAX_BODY || crate::hub::checked_address(address).is_none() {
        return NOT_SENT;
    }
    let url = format!("{}/v1/app-events", address.trim().trim_end_matches('/'));
    let build = move |t: &str| CLIENT.get().post(&url).bearer_auth(t).header("content-type", "application/json").body(body.clone());
    match send(Box::new(build)).await {
        Ok(r) => AppEventsAnswer {
            status: r.status().as_u16(),
            retry_after: r.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse().ok()),
        },
        Err(_) => NOT_SENT,
    }
}

/// On a given hub session (tests).
#[cfg(test)]
pub async fn post_on(h: &Hub, address: &str, body: String) -> AppEventsAnswer {
    post(address, body, |b| async move { h.send(address, None, |t| b(t)).await }).await
}

/// Sends a batch of usage events (the page's JSON) to the hub at `address`.
#[tauri::command]
#[specta::specta]
pub async fn hub_app_events(address: String, body: String) -> AppEventsAnswer {
    let a = address.clone();
    post(&address, body, |b| async move { crate::hub_session::send(&a, None, |t| b(t)).await }).await
}
