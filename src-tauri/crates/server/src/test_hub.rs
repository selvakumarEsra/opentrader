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
    /// Texts the page's stream sent to `/market/v1/stream/rt`.
    pub stream_texts: Mutex<Vec<String>>,
    /// `<method> <Authorization> <body>` of each `/app/v1/sync` call.
    pub sync_calls: Mutex<Vec<String>>,
    /// `<Authorization> <query>` of each `/market/v1/tickers` search.
    pub searches: Mutex<Vec<String>>,
    /// `<Authorization>|<If-None-Match>|<query>` of each `/v1/screener/india/state` request.
    pub india_states: Mutex<Vec<String>>,
    /// The India state's status (0 = 200 or 304; 403 = `market_not_allowed`).
    pub india_status: Mutex<u16>,
    /// `<Authorization> <query>` of each `/market/v1/snapshot?tickers=` request.
    pub snapshots: Mutex<Vec<String>>,
    /// `<Authorization> <path>` of each owner-only fundamentals request (`/v1/listings/…/fundamentals/company`,
    /// `/v1/fundamentals/companies`).
    pub fundamentals: Mutex<Vec<String>>,
}

/// The India screener state the stub answers: RELIANCE on NSE and BSE (its secondary listing) and INFY, as of Thu
/// 24/12/2026 (REQ-WEBB-023).
fn india_state(only: Option<&str>) -> serde_json::Value {
    let day = 1_798_050_600_000.0f64; // 24/12/2026 00:00 India time
    let all = serde_json::json!({
        "version": 1, "asof": "2026-12-24", "amfi_period": "Jul-Dec 2026",
        "tickers": ["NSE:RELIANCE", "BSE:RELIANCE", "NSE:INFY"],
        "num": {"close": [1550.2, 1549.8, 1600.0], "bar.time": [day, day, day], "bar.prev_close": [1530.0, 1530.0, 1590.0],
                "change": [1.32, 1.29, 0.63], "RSI": [55.1, 55.0, 48.0]},
        "text": {"name": ["RELIANCE INDUSTRIES LTD", "RELIANCE INDUSTRIES LTD", "INFOSYS LTD"], "exchange": ["NSE", "BSE", "NSE"],
                 "type": ["stock", "stock", "stock"], "listing": ["primary", "secondary", "primary"]}
    });
    let Some(only) = only else { return all };
    // `?tickers=`: those rows alone.
    let wanted: Vec<String> = only.split(',').map(|t| t.to_ascii_uppercase()).collect();
    let keep: Vec<usize> = (0..3).filter(|i| wanted.contains(&all["tickers"][*i].as_str().unwrap().to_string())).collect();
    let pick = |v: &serde_json::Value| serde_json::Value::Array(keep.iter().map(|i| v[*i].clone()).collect());
    let mut out = all.clone();
    out["tickers"] = pick(&all["tickers"]);
    for group in ["num", "text"] {
        for (k, v) in all[group].as_object().unwrap() {
            out[group][k] = pick(v);
        }
    }
    out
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
            get(|State(s): State<Arc<Stub>>, axum::extract::Path(rest): axum::extract::Path<String>, axum::extract::RawQuery(query): axum::extract::RawQuery, headers: HeaderMap| async move {
                let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                s.market_auth.locked().push(auth.clone());
                s.market_paths.locked().push(rest.clone());
                let known = auth == "Bearer mdh_server_token" || auth == format!("Bearer {}", s.valid.locked());
                if rest == "snapshot" && known {
                    // The bulk snapshots of the India screener's shown rows (REQ-WEBB-023.A3).
                    s.snapshots.locked().push(format!("{auth} {}", query.clone().unwrap_or_default()));
                    return Json(serde_json::json!({"tickers": [{"ticker": "NSE:RELIANCE", "updated": 1798432200000u64, "change": 21.4, "changePct": 0.73,
                        "day": {"o": 2945, "h": 2965, "l": 2940, "c": 2961.4, "v": 120000}, "prev": {"c": 2940}}]}))
                    .into_response();
                }
                if rest == "calendar/NSE" && known {
                    return Json(serde_json::json!({"exchange": "NSE", "holidays": [{"date": "2026-12-25", "name": "Christmas"}], "sessions": []})).into_response();
                }
                if rest == "tickers" && known {
                    // The search: an active listing and a closed listing of a reused symbol (REQ-INHUB-005, 010).
                    s.searches.locked().push(format!("{auth} {}", query.unwrap_or_default()));
                    return Json(serde_json::json!({"tickers": [
                        {"ticker": "NSE:RELIANCE", "name": "RELIANCE INDUSTRIES", "market": "stocks", "type": "stock", "closed": null},
                        {"ticker": "NSE:XYZ~20190315", "name": "XYZ LTD", "market": "stocks", "type": "stock", "closed": "2019-03-15"}
                    ]}))
                    .into_response();
                }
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
            "/market/v1/stream/rt",
            get(|State(s): State<Arc<Stub>>, ws: axum::extract::ws::WebSocketUpgrade| async move {
                ws.on_upgrade(move |mut socket| async move {
                    use axum::extract::ws::Message;
                    while let Some(Ok(Message::Text(t))) = socket.recv().await {
                        s.stream_texts.locked().push(t.to_string());
                        let v: serde_json::Value = serde_json::from_str(t.as_str()).unwrap_or_default();
                        let reply = match v["op"].as_str() {
                            Some("auth") => r#"[{"type":"status","status":"authenticated"}]"#.to_string(),
                            _ => r#"[{"type":"subscribed","channel":"trade:NSE:RELIANCE"},{"type":"trade","ticker":"NSE:RELIANCE","p":101}]"#.to_string(),
                        };
                        if socket.send(Message::Text(reply.into())).await.is_err() {
                            break;
                        }
                    }
                })
            }),
        )
        .route(
            "/app/v1/sync",
            axum::routing::any(|State(s): State<Arc<Stub>>, method: axum::http::Method, headers: HeaderMap, body: String| async move {
                let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                s.sync_calls.locked().push(format!("{method} {auth} {body}"));
                if method == axum::http::Method::POST {
                    let mut r = (StatusCode::TOO_MANY_REQUESTS, Json(serde_json::json!({"code": "RATE_LIMITED", "error": "Daily writes used up.", "ref": "r"}))).into_response();
                    r.headers_mut().insert(axum::http::header::RETRY_AFTER, axum::http::HeaderValue::from_static("3600"));
                    return r;
                }
                Json(serde_json::json!({"rev": 0, "epoch": 0})).into_response()
            }),
        )
        .route(
            "/v1/screener/india/state",
            get(|State(s): State<Arc<Stub>>, headers: HeaderMap, axum::extract::Query(q): axum::extract::Query<HashMap<String, String>>| async move {
                let header = |n: &str| headers.get(n).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                s.india_states.locked().push(format!("{}|{}|{}", header("authorization"), header("if-none-match"), q.get("tickers").cloned().unwrap_or_default()));
                if *s.india_status.locked() == 403 {
                    return (StatusCode::FORBIDDEN, Json(serde_json::json!({"code": "market_not_allowed", "error": "token not allowed IN"}))).into_response();
                }
                // As the hub's gateway: an ETag, a 304 on a match, and the hub's clock on every answer.
                let mut r = if header("if-none-match") == "\"s1\"" {
                    StatusCode::NOT_MODIFIED.into_response()
                } else {
                    Json(india_state(q.get("tickers").map(String::as_str))).into_response()
                };
                r.headers_mut().insert("etag", axum::http::HeaderValue::from_static("\"s1\""));
                r.headers_mut().insert("x-server-time", axum::http::HeaderValue::from_static("1798300000000"));
                r
            }),
        )
        .route(
            "/v1/listings/{listing}/fundamentals/company",
            get(|State(s): State<Arc<Stub>>, axum::extract::Path(listing): axum::extract::Path<String>, headers: HeaderMap| async move {
                let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                s.fundamentals.locked().push(format!("{auth} /v1/listings/{listing}/fundamentals/company"));
                // As the hub (REQ-SCR-009): only the owner's token reads; anyone else gets the same 404 as no data.
                if auth != format!("Bearer {}", s.valid.locked()) {
                    return hub_error(StatusCode::NOT_FOUND, "not_found");
                }
                match listing.as_str() {
                    "NSE:ABB" => Json(serde_json::json!({"listing_id": 7, "exchanges": ["NSE", "BSE"], "as_of": "2026-12-26T08:41:48Z",
                        "companies": [{"basis": "consolidated", "company_name": "ABB INDIA LTD", "face_value": 2, "current_price": 5600, "market_cap": 160414.64, "as_of": "2026-12-26T08:41:48Z"}],
                        "financials": {"consolidated": {"results_annual": [{"item": "sales", "period_end": "2025-12-31", "value": 12000.5, "unit": "inr_crore"}]}}}))
                    .into_response(),
                    "US:AAPL" => hub_error(StatusCode::NOT_FOUND, "market_not_enabled"),
                    _ => hub_error(StatusCode::NOT_FOUND, "not_found"),
                }
            }),
        )
        .route(
            "/v1/fundamentals/companies",
            get(|State(s): State<Arc<Stub>>, headers: HeaderMap| async move {
                let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                s.fundamentals.locked().push(format!("{auth} /v1/fundamentals/companies"));
                if auth != format!("Bearer {}", s.valid.locked()) {
                    return hub_error(StatusCode::NOT_FOUND, "not_found");
                }
                Json(serde_json::json!({"companies": [{"listing": "NSE:ABB", "company_name": "ABB INDIA LTD", "bases": ["consolidated"], "exchanges": ["NSE", "BSE"], "market_cap": 160414.64, "as_of": "2026-12-26T08:41:48Z"}]}))
                    .into_response()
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
