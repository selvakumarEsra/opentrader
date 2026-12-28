/*
 * The owner's market data hub (specs/fundamentals-view.md): its access token, kept in the OS keychain, and a
 * company's raw fundamentals for the company page (REQ-FUND-VIEW-001, REQ-FUND-VIEW-002).
 *
 * The hub's address is an ordinary setting (Settings > Market data hub), passed in by the page. The token never
 * leaves the keychain except as the Bearer header of a hub request: it is not logged, not returned to the page
 * (only its last 4 characters) and not put in an error. While the app is signed in to the hub (hub_session.rs), the
 * session's token is sent instead and the pasted one is not used (specs/hub-sign-in.md REQ-HSI-008).
 *
 * The data is for the owner's personal use: nothing here hands it to the MCP server, the agent or a shared file.
 */
use crate::hub_session::{Hub, SendError};
use opentrader_core::net::SharedClient;
use opentrader_core::sync::LockExt;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::AppHandle;

static CLIENT: SharedClient = SharedClient::new(|b| b.connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(30)));

const ACCOUNT: &str = "hub:token";
/// How long a company's answer is reused: the hub refreshes weekly (REQ-FUND-VIEW-002.A3).
const FRESH: Duration = Duration::from_secs(30 * 60);

/// Whether a token is saved, and its last 4 characters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct HubStatus {
    pub token_set: bool,
    pub hint: Option<String>,
}

/// One basis of the company: its `fundamentals_company` row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct HubCompany {
    pub basis: String,
    pub company_name: String,
    pub face_value: Option<f64>,
    pub current_price: Option<f64>,
    pub market_cap: Option<f64>,
    pub as_of: String,
}

/// One raw value of a statement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct HubValue {
    pub item: String,
    pub period_end: String,
    pub value: f64,
    pub unit: String,
}

/// The hub's answer (market-data-hub REQ-SCR-009): basis → statement → values.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct HubFundamentals {
    /// The hub's security-master id; a number too large for a JS number is not needed by the page, so it stays text.
    #[serde(deserialize_with = "id_text")]
    #[specta(type = String)]
    pub listing_id: String,
    /// The company's Indian exchanges, NSE first (market-data-hub REQ-SCR-013); absent from an older hub.
    #[serde(default)]
    pub exchanges: Vec<String>,
    pub as_of: String,
    pub companies: Vec<HubCompany>,
    pub financials: HashMap<String, HashMap<String, Vec<HubValue>>>,
}

fn id_text<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) => s,
        v => v.to_string(),
    })
}

/// One company of the Markets list (market-data-hub REQ-SCR-012).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct HubListedCompany {
    /// `EXCHANGE:SYMBOL`, as the company page asks for it.
    pub listing: String,
    pub company_name: String,
    pub bases: Vec<String>,
    /// As on the company page (REQ-FUND-VIEW-012); absent from an older hub.
    #[serde(default)]
    pub exchanges: Vec<String>,
    pub market_cap: Option<f64>,
    pub as_of: String,
}

#[derive(Deserialize)]
struct CompanyList {
    companies: Vec<HubListedCompany>,
}

/// Why the hub gave no data (REQ-FUND-VIEW-002's outcome table).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct HubFailure {
    /// `not_configured`, `signed_out`, `token_rejected`, `no_data`, `market_not_enabled` or `unavailable`.
    pub code: String,
    /// For `unavailable`: what the hub or the network said.
    pub detail: Option<String>,
}

impl HubFailure {
    fn new(code: &str, detail: Option<String>) -> Self {
        Self { code: code.into(), detail }
    }
}

/// The failure for a hub answer that is not a success (status and body).
pub fn failure_of(status: u16, body: &str) -> HubFailure {
    #[derive(Deserialize)]
    struct Body {
        error: Inner,
    }
    #[derive(Deserialize)]
    struct Inner {
        code: String,
        #[serde(default)]
        message: String,
    }
    let err = serde_json::from_str::<Body>(body).ok().map(|b| b.error);
    match (status, err.as_ref().map(|e| e.code.as_str())) {
        (401, _) => HubFailure::new("token_rejected", None),
        (404, Some("not_found")) => HubFailure::new("no_data", None),
        (404, Some("market_not_enabled")) => HubFailure::new("market_not_enabled", None),
        _ => HubFailure::new(
            "unavailable",
            Some(match err {
                Some(e) if !e.message.is_empty() => format!("{status} {}: {}", e.code, e.message),
                Some(e) => format!("{status} {}", e.code),
                None => format!("HTTP {status}"),
            }),
        ),
    }
}

/// The address with no trailing slash, when it is one the token may be sent to: https, or http on this computer.
pub fn checked_address(address: &str) -> Option<String> {
    let a = address.trim().trim_end_matches('/');
    let url = reqwest::Url::parse(a).ok()?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    (url.scheme() == "https" || (url.scheme() == "http" && local)).then(|| a.to_string())
}

/// A hub GET with the session's token, or `token` (the pasted one) while signed out: the answer's status and body
/// (REQ-FUND-VIEW-014). Neither, or a session the hub ended (the app is then signed out), is `signed_out`.
async fn get_text(hub: Option<&Hub>, address: &str, token: &str, url: &str) -> Result<(u16, String), HubFailure> {
    let resp = crate::hub_session::send_via(hub, address, Some(token), |t| CLIENT.get().get(url).bearer_auth(t)).await.map_err(|e| match e {
        SendError::NotConfigured | SendError::Ended => HubFailure::new("signed_out", None),
        SendError::Unreachable => HubFailure::new("unavailable", Some("hub not reachable".into())),
    })?;
    let status = resp.status().as_u16();
    let body = resp.text().await.map_err(|e| HubFailure::new("unavailable", Some(e.without_url().to_string())))?;
    Ok((status, body))
}

/// The app's hub session, when it has one.
fn session() -> Option<&'static Hub> {
    crate::hub_session::current().map(|h| &**h)
}

/// `GET <address>/v1/listings/{listing}/fundamentals/company` with the session's token or the pasted one.
pub async fn fetch(address: &str, token: &str, listing: &str) -> Result<HubFundamentals, HubFailure> {
    fetch_via(session(), address, token, listing).await
}

pub(crate) async fn fetch_via(hub: Option<&Hub>, address: &str, token: &str, listing: &str) -> Result<HubFundamentals, HubFailure> {
    let path = format!("{address}/v1/listings/{}/fundamentals/company", listing.trim().to_uppercase());
    let (status, body) = get_text(hub, address, token, &path).await?;
    if status != 200 {
        return Err(failure_of(status, &body));
    }
    serde_json::from_str(&body).map_err(|e| HubFailure::new("unavailable", Some(format!("unreadable answer: {e}"))))
}

/// `GET <address>/v1/fundamentals/companies` with the token (REQ-FUND-VIEW-011).
pub async fn fetch_companies(address: &str, token: &str) -> Result<Vec<HubListedCompany>, HubFailure> {
    fetch_companies_via(session(), address, token).await
}

pub(crate) async fn fetch_companies_via(hub: Option<&Hub>, address: &str, token: &str) -> Result<Vec<HubListedCompany>, HubFailure> {
    let (status, body) = get_text(hub, address, token, &format!("{address}/v1/fundamentals/companies")).await?;
    if status != 200 {
        return Err(failure_of(status, &body));
    }
    serde_json::from_str::<CompanyList>(&body)
        .map(|l| l.companies)
        .map_err(|e| HubFailure::new("unavailable", Some(format!("unreadable answer: {e}"))))
}

fn credential(app: &AppHandle) -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(&app.config().identifier, ACCOUNT)
}

pub(crate) fn token(app: &AppHandle) -> Option<String> {
    match credential(app).and_then(|e| e.get_password()) {
        Ok(t) if !t.is_empty() => Some(t),
        Ok(_) | Err(keyring::Error::NoEntry) => None,
        Err(e) => {
            eprintln!("[hub] token not read from the credential store: {e}");
            None
        }
    }
}

fn status_of(token: Option<&str>) -> HubStatus {
    HubStatus {
        token_set: token.is_some(),
        hint: token.map(|t| t.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect()),
    }
}

/// The checked address and the pasted token, when the app may call the hub: signed in to it, or a token pasted
/// (empty while only signed in). Else why not: no address (`not_configured`), or neither a session nor a pasted
/// token (`signed_out`, REQ-FUND-VIEW-014.A2).
fn configured(app: &AppHandle, address: &str) -> Result<(String, String), HubFailure> {
    let address = checked_address(address).ok_or_else(|| HubFailure::new("not_configured", None))?;
    let pasted = token(app).unwrap_or_default();
    usable(&address, crate::hub_session::signed_in_to(&address), pasted)
}

fn usable(address: &str, signed_in: bool, pasted: String) -> Result<(String, String), HubFailure> {
    if signed_in || !pasted.is_empty() {
        Ok((address.to_string(), pasted))
    } else {
        Err(HubFailure::new("signed_out", None))
    }
}

/// The hub session changed (signed in, out, or another account): nothing read with the old one is reused.
pub fn session_changed() {
    MEMO.0.locked().clear();
    crate::hub_market::token_changed();
}

/// Answers kept per listing (REQ-FUND-VIEW-002.A3).
#[derive(Default)]
struct Memo(Mutex<HashMap<String, (Instant, HubFundamentals)>>);

static MEMO: std::sync::LazyLock<Memo> = std::sync::LazyLock::new(Memo::default);

/// Whether a token is saved (REQ-FUND-VIEW-001).
#[tauri::command]
#[specta::specta]
pub fn hub_status(app: AppHandle) -> HubStatus {
    status_of(token(&app).as_deref())
}

/// Saves the hub token in the OS keychain.
#[tauri::command]
#[specta::specta]
pub fn hub_set_token(app: AppHandle, token: String) -> Result<HubStatus, String> {
    let t = token.trim();
    if t.is_empty() {
        return Err("The token is empty.".into());
    }
    credential(&app).and_then(|e| e.set_password(t)).map_err(|e| format!("The credential store refused: {e}"))?;
    MEMO.0.locked().clear();
    crate::hub_market::token_changed();
    Ok(status_of(Some(t)))
}

/// Removes the hub token from the OS keychain.
#[tauri::command]
#[specta::specta]
pub fn hub_forget_token(app: AppHandle) -> Result<HubStatus, String> {
    match credential(&app).and_then(|e| e.delete_credential()) {
        Ok(()) | Err(keyring::Error::NoEntry) => {}
        Err(e) => return Err(format!("The credential store refused: {e}")),
    }
    MEMO.0.locked().clear();
    crate::hub_market::token_changed();
    Ok(status_of(None))
}

/// Checks the address and the saved token against the hub: `ok`, `token_rejected`, `unreachable` or
/// `not_configured` (REQ-FUND-VIEW-001.A2).
#[tauri::command]
#[specta::specta]
pub async fn hub_test(app: AppHandle, address: String) -> String {
    let Ok((address, token)) = configured(&app, &address) else {
        return "not_configured".into();
    };
    // Any listing will do: only whether the hub takes the token (the session's, else the pasted one) matters.
    let url = format!("{address}/v1/instruments");
    match crate::hub_session::send(&address, Some(&token), |t| CLIENT.get().get(&url).query(&[("q", "A"), ("limit", "1")]).bearer_auth(t)).await {
        Err(SendError::NotConfigured) => "not_configured".into(),
        Err(SendError::Ended) => "token_rejected".into(),
        Err(SendError::Unreachable) => "unreachable".into(),
        Ok(r) if r.status().as_u16() == 401 => "token_rejected".into(),
        Ok(r) if r.status().is_success() => "ok".into(),
        Ok(_) => "unreachable".into(),
    }
}

/// A company's raw fundamentals (REQ-FUND-VIEW-002), `listing` as `EXCHANGE:SYMBOL`.
#[tauri::command]
#[specta::specta]
pub async fn hub_company_fundamentals(app: AppHandle, address: String, listing: String) -> Result<HubFundamentals, HubFailure> {
    let (address, token) = configured(&app, &address)?;
    company(&address, &token, &listing).await
}

/// The company's answer, from the memo while it is fresh, else from the hub.
async fn company(address: &str, token: &str, listing: &str) -> Result<HubFundamentals, HubFailure> {
    // Per account: another account (an owner and a non-owner) gets its own answer (REQ-FUND-VIEW-014).
    let account = crate::hub_session::account_of(address).unwrap_or_default();
    let key = format!("{address}|{account}|{}", listing.trim().to_uppercase());
    if let Some((at, v)) = MEMO.0.locked().get(&key) {
        if at.elapsed() < FRESH {
            return Ok(v.clone());
        }
    }
    let v = fetch(address, token, listing).await?;
    MEMO.0.locked().insert(key, (Instant::now(), v.clone()));
    Ok(v)
}

/// The companies with stored fundamentals, for the Markets dialog (REQ-FUND-VIEW-011).
#[tauri::command]
#[specta::specta]
pub async fn hub_fundamentals_companies(app: AppHandle, address: String) -> Result<Vec<HubListedCompany>, HubFailure> {
    let (address, token) = configured(&app, &address)?;
    fetch_companies(&address, &token).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A one-request hub on this computer: answers `status` and `body`, and gives back the request it read.
    async fn stub(status: u16, body: &'static str) -> (String, tokio::task::JoinHandle<String>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let task = tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let n = s.read(&mut buf).await.unwrap();
            let reply = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            s.write_all(reply.as_bytes()).await.unwrap();
            String::from_utf8_lossy(&buf[..n]).into_owned()
        });
        (addr, task)
    }

    const POLYCAB: &str = r#"{"listing_id": 12345678901234567890, "as_of": "2026-12-24T10:00:00Z",
      "companies": [{"basis": "consolidated", "company_name": "Polycab India Ltd", "face_value": 10, "current_price": 7145, "market_cap": null, "as_of": "2026-12-24T10:00:00Z"}],
      "financials": {"consolidated": {
        "results_annual": [{"item": "sales", "period_end": "2026-03-31", "value": 28883.79, "unit": "inr_crore"}],
        "market": [{"item": "year_end_price", "period_end": "2026-03-31", "value": 6843.5, "unit": "inr"}]}}}"#;

    // specs/fundamentals-view.md REQ-FUND-VIEW-002.A1, A4
    #[tokio::test]
    async fn reads_the_company_with_the_token() {
        let (addr, req) = stub(200, POLYCAB).await;
        let v = fetch(&addr, "mdh_live_secret", "nse:polycab").await.unwrap();
        let req = req.await.unwrap();
        assert!(req.starts_with("GET /v1/listings/NSE:POLYCAB/fundamentals/company "), "{req}");
        assert!(req.to_lowercase().contains("authorization: bearer mdh_live_secret"));
        let c = &v.financials["consolidated"];
        assert_eq!(c["results_annual"][0].value, 28883.79);
        assert_eq!(c["market"][0].value, 6843.5);
        assert_eq!(v.companies[0].market_cap, None);
        assert_eq!(v.listing_id, "12345678901234567890");
    }

    // specs/fundamentals-view.md REQ-FUND-VIEW-002.A2
    #[tokio::test]
    async fn each_failure_has_its_outcome() {
        for (status, body, code) in [
            (401, r#"{"error":{"code":"token_revoked","message":"x"}}"#, "token_rejected"),
            (404, r#"{"error":{"code":"not_found","message":"no fundamentals for this listing"}}"#, "no_data"),
            (404, r#"{"error":{"code":"market_not_enabled","message":"x"}}"#, "market_not_enabled"),
            (404, r#"{"error":{"code":"unknown_resource","message":"no such resource"}}"#, "unavailable"),
            (502, r#"{"error":{"code":"upstream_error","message":"retry"}}"#, "unavailable"),
            (200, "not json", "unavailable"),
        ] {
            let (addr, _req) = stub(status, body).await;
            let e = fetch(&addr, "t", "NSE:POLYCAB").await.unwrap_err();
            assert_eq!(e.code, code, "{status} {body}");
        }
        let e = fetch("http://127.0.0.1:1", "t", "NSE:X").await.unwrap_err();
        assert_eq!(e.code, "unavailable");
    }

    // specs/fundamentals-view.md REQ-FUND-VIEW-011.A1
    #[tokio::test]
    async fn lists_the_companies() {
        let (addr, req) = stub(
            200,
            r#"{"companies":[{"listing":"BSE:ADVPETR-B","company_name":"ADVANCE PETROCHEMICALS LTD","bases":["standalone"],"market_cap":55.64,"as_of":"2026-12-24T15:22:17Z"},
                {"listing":"NSE:POLYCAB","company_name":"POLYCAB INDIA LTD","bases":["consolidated","standalone"],"market_cap":null,"as_of":"2026-12-24T10:00:00Z"}]}"#,
        )
        .await;
        let list = fetch_companies(&addr, "t").await.unwrap();
        assert!(req.await.unwrap().starts_with("GET /v1/fundamentals/companies "));
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].listing, "BSE:ADVPETR-B");
        assert_eq!(list[1].market_cap, None);
        let (addr, _req) = stub(404, r#"{"error":{"code":"not_found","message":"no fundamentals for this listing"}}"#).await;
        assert_eq!(fetch_companies(&addr, "t").await.unwrap_err().code, "no_data");
    }

    // specs/fundamentals-view.md REQ-FUND-VIEW-012.A1, A2, A3
    #[tokio::test]
    async fn reads_the_exchanges() {
        let (addr, _req) = stub(
            200,
            r#"{"listing_id": "1", "exchanges": ["NSE", "BSE"], "as_of": "2026-12-24T10:00:00Z", "companies": [], "financials": {}}"#,
        )
        .await;
        assert_eq!(fetch(&addr, "t", "NSE:POLYCAB").await.unwrap().exchanges, ["NSE", "BSE"]);
        let (addr, _req) = stub(200, POLYCAB).await;
        assert!(fetch(&addr, "t", "NSE:POLYCAB").await.unwrap().exchanges.is_empty(), "an older hub sends none");
        let (addr, _req) = stub(
            200,
            r#"{"companies":[{"listing":"BSE:ADVPETR-B","company_name":"A","bases":["standalone"],"exchanges":["BSE"],"market_cap":1,"as_of":"2026-12-24T15:22:17Z"},
                {"listing":"NSE:POLYCAB","company_name":"P","bases":["consolidated"],"market_cap":null,"as_of":"2026-12-24T10:00:00Z"}]}"#,
        )
        .await;
        let list = fetch_companies(&addr, "t").await.unwrap();
        assert_eq!(list[0].exchanges, ["BSE"]);
        assert!(list[1].exchanges.is_empty());
    }

    // specs/fundamentals-view.md REQ-FUND-VIEW-002.A3: the stub answers once, so a second hub request would fail.
    #[tokio::test]
    async fn a_fresh_answer_is_reused() {
        let (addr, _req) = stub(200, POLYCAB).await;
        let a = company(&addr, "t", "NSE:POLYCAB").await.unwrap();
        let b = company(&addr, "t", "nse:polycab").await.unwrap();
        assert_eq!(a, b);
        let key = format!("{addr}||NSE:POLYCAB");
        MEMO.0.locked().get_mut(&key).unwrap().0 = Instant::now() - FRESH;
        assert!(company(&addr, "t", "NSE:POLYCAB").await.is_err(), "a stale answer asks the hub again");
    }

    // specs/fundamentals-view.md REQ-FUND-VIEW-014.A2: no session and no pasted token make no request.
    #[tokio::test]
    async fn signed_out_without_a_session_or_a_token() {
        assert_eq!(usable("https://hub.example", false, String::new()).unwrap_err().code, "signed_out");
        assert!(usable("https://hub.example", true, String::new()).is_ok());
        assert!(usable("https://hub.example", false, "mdh_live_x".into()).is_ok());
        let (addr, req) = stub(200, POLYCAB).await;
        assert_eq!(fetch_via(None, &addr, "", "NSE:POLYCAB").await.unwrap_err().code, "signed_out");
        assert_eq!(fetch_companies_via(None, &addr, "").await.unwrap_err().code, "signed_out");
        req.abort();
    }

    #[test]
    fn token_hint_and_errors_hold_no_token() {
        assert_eq!(status_of(Some("mdh_live_abcd1234")).hint.as_deref(), Some("1234"));
        assert_eq!(status_of(None), HubStatus { token_set: false, hint: None });
        let f = failure_of(500, "{}");
        assert_eq!(f.detail.as_deref(), Some("HTTP 500"));
    }

    // specs/fundamentals-view.md REQ-FUND-VIEW-001.A3
    #[test]
    fn only_https_or_this_computer() {
        assert_eq!(checked_address("https://hub.example.com/").as_deref(), Some("https://hub.example.com"));
        assert_eq!(checked_address("http://localhost:8089").as_deref(), Some("http://localhost:8089"));
        assert_eq!(checked_address("http://127.0.0.1:8089").as_deref(), Some("http://127.0.0.1:8089"));
        assert_eq!(checked_address("http://hub.example.com"), None);
        assert_eq!(checked_address("hub.example.com"), None);
        assert_eq!(checked_address(""), None);
    }
}
