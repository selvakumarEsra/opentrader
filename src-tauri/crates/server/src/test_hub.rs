//! A market data hub on this computer for the server's tests: OAuth metadata, token, user-info, revoke, the Market
//! API's bars and the usage events route. It records what it was asked.
use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use opentrader_core::sync::LockExt;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Stub {
    pub addr: Mutex<String>,
    pub token_requests: AtomicUsize,
    pub forms: Mutex<Vec<HashMap<String, String>>>,
    pub revoked: Mutex<Vec<String>>,
    /// The access token the hub accepts now.
    pub valid: Mutex<String>,
    /// The scope of the token answers.
    pub scope: Mutex<String>,
    /// The Authorization header of each Market API request.
    pub market_auth: Mutex<Vec<String>>,
    /// The path of each Market API request.
    pub market_paths: Mutex<Vec<String>>,
    /// The user-info answer's status (0 = 200).
    pub userinfo_status: Mutex<u16>,
    pub userinfo_requests: AtomicUsize,
    /// The token endpoint's status (0 = 200).
    pub token_status: Mutex<u16>,
    /// (Authorization header, body) of each `POST /v1/app-events`.
    pub app_events: Mutex<Vec<(String, String)>>,
}

fn hub_error(status: StatusCode, code: &str) -> axum::response::Response {
    (status, Json(serde_json::json!({"error": {"code": code, "message": code}}))).into_response()
}

pub async fn stub_hub(scope: &str) -> (String, Arc<Stub>) {
    let s = Arc::new(Stub { scope: Mutex::new(scope.into()), ..Default::default() });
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
            post(|State(s): State<Arc<Stub>>, Form(f): Form<HashMap<String, String>>| async move {
                let status = *s.token_status.locked();
                if status != 0 {
                    return hub_error(StatusCode::from_u16(status).unwrap(), "unavailable");
                }
                let n = s.token_requests.fetch_add(1, Ordering::SeqCst);
                s.forms.locked().push(f);
                let access = format!("mdh_live_access{n}");
                *s.valid.locked() = access.clone();
                Json(serde_json::json!({"access_token": access, "refresh_token": format!("mdh_refresh_{n}"), "token_type": "Bearer",
                    "expires_in": 3600, "scope": s.scope.locked().clone()}))
                .into_response()
            }),
        )
        .route(
            "/oauth/userinfo",
            get(|State(s): State<Arc<Stub>>| async move {
                s.userinfo_requests.fetch_add(1, Ordering::SeqCst);
                match *s.userinfo_status.locked() {
                    0 => Json(serde_json::json!({"sub": "7", "email": "asha@example.com", "name": "Asha"})).into_response(),
                    401 => hub_error(StatusCode::UNAUTHORIZED, "token_revoked"),
                    other => hub_error(StatusCode::from_u16(other).unwrap(), "unavailable"),
                }
            }),
        )
        .route(
            "/oauth/revoke",
            post(|State(s): State<Arc<Stub>>, Form(f): Form<HashMap<String, String>>| async move {
                s.revoked.locked().push(f.get("token").cloned().unwrap_or_default());
                if let Some(t) = f.get("token") {
                    if t.starts_with("mdh_refresh_") {
                        *s.valid.locked() = "revoked".into();
                    }
                }
                StatusCode::OK
            }),
        )
        .route(
            "/market/v1/{*rest}",
            get(|State(s): State<Arc<Stub>>, axum::extract::Path(rest): axum::extract::Path<String>, headers: HeaderMap| async move {
                let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                s.market_auth.locked().push(auth.clone());
                s.market_paths.locked().push(rest.clone());
                if auth == "Bearer mdh_server_token" {
                    return (StatusCode::OK, Json(serde_json::json!({"t": [1766030100000u64], "o": [1], "h": [2], "l": [0.5], "c": [1.5], "v": [10]}))).into_response();
                }
                if auth == format!("Bearer {}", s.valid.locked()) {
                    (StatusCode::OK, Json(serde_json::json!({"t": [1], "c": [2]}))).into_response()
                } else {
                    hub_error(StatusCode::UNAUTHORIZED, "token_revoked")
                }
            }),
        )
        .route(
            "/v1/app-events",
            post(|State(s): State<Arc<Stub>>, headers: HeaderMap, body: String| async move {
                let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                s.app_events.locked().push((auth, body));
                (StatusCode::ACCEPTED, Json(serde_json::json!({"accepted": 1, "dropped": 0})))
            }),
        )
        .with_state(s.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
    *s.addr.locked() = addr.clone();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (addr, s)
}
