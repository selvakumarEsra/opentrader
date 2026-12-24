/*
 * Settings > Company data: the owner's market-data hub that serves a company's raw fundamentals (REQ-FUND-002).
 * The base URL is saved in the app's config folder; the API token goes to the system's encrypted credential store
 * (as the proxy password does, network.rs) and never leaves this side: the webview only learns whether one is saved.
 * Every request is made here, once, with no retry: a failure is reported as one of the plain `HubError`s.
 */
use opentrader_core::files;
use opentrader_core::net::SharedClient;
use reqwest::{StatusCode, Url};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Manager};

const FILE: &str = "company_data.json";
/// Name of the token in the credential store (the service is the app's identifier).
const ACCOUNT: &str = "company-data-token";

static CLIENT: SharedClient = SharedClient::new(|b| b.connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(30)));

/// What the settings file holds: never the token.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedFile {
    base_url: String,
    /// The credential store holds a token (it isn't read without a request: the system may ask the user).
    has_token: bool,
}

/// What the Settings tab sees.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct CompanyDataSettings {
    pub base_url: String,
    pub has_token: bool,
}

/// Why the hub gave no company. The webview words each one (`hubErrorMessage`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", content = "message", rename_all = "snake_case")]
pub enum HubError {
    /// No URL or no token saved: nothing was sent.
    NotSetUp,
    /// 401.
    TokenRefused,
    /// 404, or no India listing for the symbol.
    NoData,
    /// No connection, or no answer in time.
    Unreachable,
    Other(String),
}

/// Where the token is kept: the system's credential store, or memory in tests.
trait Secrets {
    fn get(&self) -> Option<String>;
    /// An empty token removes the saved one.
    fn set(&self, token: &str) -> Result<(), String>;
}

struct Keychain(String);

impl Keychain {
    fn of(app: &AppHandle) -> Self {
        Self(app.config().identifier.clone())
    }
    fn entry(&self) -> keyring::Result<keyring::Entry> {
        keyring::Entry::new(&self.0, ACCOUNT)
    }
}

impl Secrets for Keychain {
    fn get(&self) -> Option<String> {
        match self.entry().and_then(|e| e.get_password()) {
            Ok(token) => Some(token),
            Err(keyring::Error::NoEntry) => None,
            Err(e) => {
                eprintln!("[company-data] token not read: {e}");
                None
            }
        }
    }
    fn set(&self, token: &str) -> Result<(), String> {
        let entry = self.entry().map_err(|e| format!("credential store: {e}"))?;
        let r = if token.is_empty() {
            match entry.delete_credential() {
                Err(keyring::Error::NoEntry) => Ok(()),
                other => other,
            }
        } else {
            entry.set_password(token)
        };
        r.map_err(|e| format!("credential store: {e}"))
    }
}

fn config_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_config_dir().map_err(|e| e.to_string())
}

fn load(dir: &Path) -> CompanyDataSettings {
    let file: SavedFile = files::load_or_default(&dir.join(FILE));
    CompanyDataSettings { base_url: file.base_url, has_token: file.has_token }
}

/// Saves the URL, and the token when one is given (`None` keeps the saved one, an empty one removes it). An error:
/// the token couldn't be stored (the URL is saved, and no token is marked saved).
fn save(dir: &Path, secrets: &dyn Secrets, base_url: &str, token: Option<&str>) -> Result<CompanyDataSettings, String> {
    let base_url = base_url.trim().trim_end_matches('/').to_string();
    let (has_token, stored) = match token.map(str::trim) {
        None => (load(dir).has_token, Ok(())),
        Some(t) => {
            let r = secrets.set(t);
            (r.is_ok() && !t.is_empty(), r)
        }
    };
    files::save_json(&dir.join(FILE), &SavedFile { base_url: base_url.clone(), has_token }).map_err(|e| e.to_string())?;
    stored.map(|()| CompanyDataSettings { base_url, has_token })
}

/// The hub's URL and token, or `NotSetUp` when either is missing.
fn connection(dir: &Path, secrets: &dyn Secrets) -> Result<(String, String), HubError> {
    let settings = load(dir);
    if settings.base_url.trim().is_empty() || !settings.has_token {
        return Err(HubError::NotSetUp);
    }
    match secrets.get() {
        Some(token) if !token.is_empty() => Ok((settings.base_url, token)),
        _ => Err(HubError::NotSetUp),
    }
}

/// `base` with `segments` appended to its path (each one escaped).
fn endpoint(base: &str, segments: &[&str]) -> Result<Url, HubError> {
    let mut url = Url::parse(base).map_err(|_| HubError::Other(format!("not a valid address: {base}")))?;
    url.path_segments_mut()
        .map_err(|()| HubError::Other(format!("not a valid address: {base}")))?
        .pop_if_empty()
        .extend(segments);
    Ok(url)
}

/// One GET with the token, no retry: the answer's body.
async fn hub_get(url: Url, token: &str, query: &[(&str, &str)]) -> Result<String, HubError> {
    let resp = CLIENT.get().get(url).bearer_auth(token).query(query).send().await.map_err(|e| {
        if e.is_connect() || e.is_timeout() {
            HubError::Unreachable
        } else {
            HubError::Other(e.to_string())
        }
    })?;
    match resp.status() {
        StatusCode::UNAUTHORIZED => return Err(HubError::TokenRefused),
        StatusCode::NOT_FOUND => return Err(HubError::NoData),
        s if !s.is_success() => return Err(HubError::Other(format!("the hub answered {s}"))),
        _ => {}
    }
    resp.text().await.map_err(|e| if e.is_timeout() { HubError::Unreachable } else { HubError::Other(format!("unreadable answer: {e}")) })
}

/// The exchange names the hub may give an app exchange (its own, or the market identifier code).
fn exchange_names(exchange: &str) -> Option<[&'static str; 2]> {
    match exchange {
        "NSE" => Some(["NSE", "XNSE"]),
        "BSE" => Some(["BSE", "XBOM"]),
        _ => None,
    }
}

/// The `{listing}` of the hub's search result that is `exchange:symbol` in India (an equity first), or `None`.
fn pick_listing(found: &serde_json::Value, exchange: &str, symbol: &str) -> Option<String> {
    let names = exchange_names(exchange)?;
    let text = |v: &serde_json::Value, key: &str| v.get(key).and_then(|x| x.as_str()).unwrap_or("").to_ascii_uppercase();
    let candidates: Vec<&serde_json::Value> = found
        .get("instruments")?
        .as_array()?
        .iter()
        .filter(|i| names.contains(&text(i, "exchange").as_str()) && text(i, "symbol") == symbol)
        .filter(|i| matches!(text(i, "market").as_str(), "" | "IN"))
        .collect();
    let chosen = candidates.iter().find(|i| text(i, "instrument_type") == "EQ").or(candidates.first())?;
    if let Some(id) = chosen.get("listing_id").filter(|v| v.is_number()) {
        return Some(id.to_string());
    }
    match chosen.get("listing").and_then(|l| l.as_str()) {
        Some(l) if !l.is_empty() => Some(l.to_string()),
        _ => Some(format!("{}:{}", text(chosen, "exchange"), symbol)),
    }
}

/// The company's raw fundamentals, the hub's JSON answer as it is (REQ-SCR-009): the listing found by search, then its
/// company.
async fn fetch_company_from(base: &str, token: &str, ticker: &str) -> Result<String, HubError> {
    let (exchange, symbol) = ticker.split_once(':').ok_or(HubError::NoData)?;
    let (exchange, symbol) = (exchange.trim().to_ascii_uppercase(), symbol.trim().to_ascii_uppercase());
    if exchange_names(&exchange).is_none() || symbol.is_empty() {
        return Err(HubError::NoData);
    }
    let found = hub_get(endpoint(base, &["v1", "instruments"])?, token, &[("q", &symbol), ("exchange", &exchange), ("limit", "20")]).await?;
    let found: serde_json::Value = serde_json::from_str(&found).map_err(|e| HubError::Other(format!("unreadable answer: {e}")))?;
    let listing = pick_listing(&found, &exchange, &symbol).ok_or(HubError::NoData)?;
    hub_get(endpoint(base, &["v1", "listings", &listing, "fundamentals", "company"])?, token, &[]).await
}

/// The connection check: one search request.
async fn test_from(base: &str, token: &str) -> Result<(), HubError> {
    hub_get(endpoint(base, &["v1", "instruments"])?, token, &[("q", "NIFTY"), ("limit", "1")]).await.map(|_| ())
}

#[tauri::command]
#[specta::specta]
pub fn get_company_data_settings(app: AppHandle) -> CompanyDataSettings {
    config_dir(&app).map(|d| load(&d)).unwrap_or(CompanyDataSettings { base_url: String::new(), has_token: false })
}

/// Saves the hub's URL and, when given, its token (`null` keeps the saved token, `""` removes it).
#[tauri::command]
#[specta::specta]
pub fn set_company_data_settings(app: AppHandle, base_url: String, token: Option<String>) -> Result<CompanyDataSettings, String> {
    save(&config_dir(&app)?, &Keychain::of(&app), &base_url, token.as_deref())
}

#[tauri::command]
#[specta::specta]
pub async fn test_company_data(app: AppHandle) -> Result<(), HubError> {
    let dir = config_dir(&app).map_err(HubError::Other)?;
    let (base, token) = connection(&dir, &Keychain::of(&app))?;
    test_from(&base, &token).await
}

/// The raw fundamentals of an NSE or BSE stock (`NSE:POLYCAB`, `BSE:506906`): the hub's JSON text as it served it
/// (the webview parses it).
#[tauri::command]
#[specta::specta]
pub async fn fetch_company(app: AppHandle, symbol: String) -> Result<String, HubError> {
    let dir = config_dir(&app).map_err(HubError::Other)?;
    let (base, token) = connection(&dir, &Keychain::of(&app))?;
    fetch_company_from(&base, &token, &symbol).await
}

/// Factory reset: the file and the stored token gone.
#[tauri::command]
#[specta::specta]
pub fn reset_company_data(app: AppHandle) -> Result<(), String> {
    if let Ok(dir) = config_dir(&app) {
        let _ = std::fs::remove_file(dir.join(FILE));
    }
    Keychain::of(&app).set("")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Memory(Mutex<Option<String>>);
    impl Secrets for Memory {
        fn get(&self) -> Option<String> {
            self.0.lock().unwrap().clone()
        }
        fn set(&self, token: &str) -> Result<(), String> {
            *self.0.lock().unwrap() = (!token.is_empty()).then(|| token.to_string());
            Ok(())
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ot-company-data-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A hub on a local port answering every request with `answer(path)`; returns its URL and the request count.
    fn stub_hub(answer: fn(&str) -> (u16, String)) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let count = Arc::new(AtomicUsize::new(0));
        let seen = count.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                }
                seen.fetch_add(1, Ordering::SeqCst);
                let head = String::from_utf8_lossy(&buf);
                let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
                let (status, body) = answer(&path);
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        (url, count)
    }

    #[test]
    fn blank_url_in_a_hand_edited_file_is_not_set_up() {
        let dir = temp_dir("blank-url");
        let secrets = Memory::default();
        save(&dir, &secrets, "https://hub.example", Some("tok")).unwrap();
        files::save_json(&dir.join(FILE), &SavedFile { base_url: "   ".into(), has_token: true }).unwrap();
        assert!(matches!(connection(&dir, &secrets), Err(HubError::NotSetUp)));
    }

    #[test]
    fn req_fund_002_a1_token_not_in_file_or_dto() {
        let dir = temp_dir("a1");
        let secrets = Memory::default();
        let token = "s3cret-hub-token-Zq9";
        let shown = save(&dir, &secrets, "https://hub.example/ ", Some(token)).unwrap();
        // In the credential store…
        assert_eq!(secrets.get().as_deref(), Some(token));
        // …and nowhere else: not in the file, not in what the webview gets.
        let file = std::fs::read_to_string(dir.join(FILE)).unwrap();
        assert!(!file.contains(token), "token written to {FILE}: {file}");
        let dto = serde_json::to_string(&shown).unwrap();
        assert!(!dto.contains(token), "token sent to the webview: {dto}");
        assert_eq!(shown, CompanyDataSettings { base_url: "https://hub.example".into(), has_token: true });
        assert_eq!(load(&dir), shown);
        // Saving the URL alone keeps the token; an empty token removes it.
        assert!(save(&dir, &secrets, "https://other.example", None).unwrap().has_token);
        assert_eq!(secrets.get().as_deref(), Some(token));
        assert!(!save(&dir, &secrets, "https://other.example", Some("")).unwrap().has_token);
        assert_eq!(secrets.get(), None);
    }

    #[tokio::test]
    async fn req_fund_002_a2_401() {
        let (url, count) = stub_hub(|_| (401, r#"{"error":"unauthorized"}"#.into()));
        assert_eq!(test_from(&url, "t").await, Err(HubError::TokenRefused));
        assert_eq!(count.load(Ordering::SeqCst), 1);
        let (url, count) = stub_hub(|_| (401, r#"{"error":"unauthorized"}"#.into()));
        assert_eq!(fetch_company_from(&url, "t", "NSE:POLYCAB").await, Err(HubError::TokenRefused));
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn req_fund_002_a2_404() {
        let (url, count) = stub_hub(|_| (404, r#"{"error":"not_found"}"#.into()));
        assert_eq!(test_from(&url, "t").await, Err(HubError::NoData));
        assert_eq!(count.load(Ordering::SeqCst), 1);
        let (url, count) = stub_hub(|_| (404, r#"{"error":"not_found"}"#.into()));
        assert_eq!(fetch_company_from(&url, "t", "BSE:506906").await, Err(HubError::NoData));
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn req_fund_002_a2_closed_port() {
        let url = {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}", listener.local_addr().unwrap())
        };
        assert_eq!(test_from(&url, "t").await, Err(HubError::Unreachable));
        assert_eq!(fetch_company_from(&url, "t", "NSE:POLYCAB").await, Err(HubError::Unreachable));
    }

    #[tokio::test]
    async fn req_fund_002_a3_not_set_up_no_request() {
        let (url, count) = stub_hub(|_| (200, "{}".into()));
        let dir = temp_dir("a3");
        let secrets = Memory::default();
        // Nothing saved; then a URL with no token; then a token with no URL.
        assert_eq!(connection(&dir, &secrets), Err(HubError::NotSetUp));
        save(&dir, &secrets, &url, None).unwrap();
        assert_eq!(connection(&dir, &secrets), Err(HubError::NotSetUp));
        save(&dir, &secrets, "", Some("t")).unwrap();
        assert_eq!(connection(&dir, &secrets), Err(HubError::NotSetUp));
        assert_eq!(count.load(Ordering::SeqCst), 0);
    }

    /// The search, then the company, returned as the hub sent it.
    #[tokio::test]
    async fn fetch_company_resolves_the_listing_then_returns_the_body_verbatim() {
        let (url, count) = stub_hub(|path| {
            if path.starts_with("/v1/instruments?") {
                assert!(path.contains("q=POLYCAB") && path.contains("exchange=NSE"), "{path}");
                (200, r#"{"instruments":[
                    {"exchange":"NSE","symbol":"POLYCAB24DECFUT","instrument_type":"FUT","market":"IN","listing":"NSE:POLYCAB24DECFUT"},
                    {"exchange":"BSE","symbol":"POLYCAB","instrument_type":"EQ","market":"IN","listing":"BSE:POLYCAB"},
                    {"exchange":"NSE","symbol":"POLYCAB","instrument_type":"EQ","market":"IN","listing":"NSE:POLYCAB"}]}"#.into())
            } else if path == "/v1/listings/NSE:POLYCAB/fundamentals/company" {
                (200, r#"{"listing_id":7,"companies":[{"basis":"consolidated","company_name":"POLYCAB INDIA LTD"}],"financials":{}}"#.into())
            } else {
                (404, "{}".into())
            }
        });
        let body = fetch_company_from(&url, "t", "NSE:POLYCAB").await.unwrap();
        assert_eq!(body, r#"{"listing_id":7,"companies":[{"basis":"consolidated","company_name":"POLYCAB INDIA LTD"}],"financials":{}}"#);
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn pick_listing_accepts_market_codes_and_listing_ids() {
        let found = serde_json::json!({"instruments": [
            {"exchange": "XBOM", "symbol": "506906", "listing_id": 129575363289284608u64},
        ]});
        assert_eq!(pick_listing(&found, "BSE", "506906").as_deref(), Some("129575363289284608"));
        assert_eq!(pick_listing(&found, "NSE", "506906"), None);
        assert_eq!(pick_listing(&serde_json::json!({"instruments": []}), "BSE", "506906"), None);
    }
}
