/*
 * The desktop app's session at the owner's market data hub (specs/hub-sign-in.md, HSI-DOC): sign-in through the hub
 * portal in the system browser, back to the app on a loopback address (RFC 8252), the tokens in the OS keychain, a
 * silent refresh, and sign-out. The page's side is src/data/hub/session.ts.
 *
 * What the rest of the app uses:
 *  - Rust: `send(address, pasted, build)` makes a hub request with the session's access token (refreshed first when
 *    due, one refresh + one retry on a `401`), or with the pasted Settings token while signed out (REQ-HSI-008);
 *    `bearer(address, pasted)` gives that token; `signed_in_to(address)` says whether a session exists for it;
 *    `has_scope(address, scope)` whether the hub granted it (`stream:rt` before opening the real-time stream).
 *  - Commands (bindings): `hub_session_get`, `hub_sign_in`, `hub_sign_in_cancel`, `hub_sign_out`,
 *    `hub_auth_header`, `hub_auth_retry`; and the event `HubSessionChanged`, sent to every window on sign-in,
 *    sign-out (also when the hub ended the session) and account switch.
 *
 * The tokens never leave Rust except as a request's Bearer header, or the header the page asks for to make a hub
 * request itself (`hub_auth_header`). They are not logged, not put in an error, not in the settings or `kv`
 * (REQ-HSI-004). One refresh runs at a time for the whole app, all windows (REQ-HSI-005): the hub revokes the grant
 * when a replaced refresh token is presented again.
 */
use opentrader_core::hub_oauth::{self, Grant, GrantError, Metadata, Tokens, UserInfo, CANCELLED, NOT_COMPLETED, SESSION_ENDED};
use opentrader_core::sync::LockExt;
use reqwest::{RequestBuilder, Response};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;
use tauri::AppHandle;
use tauri_specta::Event;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Notify;

/// Name of the session in the credential store (the service is the app's identifier).
const ACCOUNT: &str = "hub:session";
/// A sign-in left unanswered in the browser ends after this (REQ-HSI-002).
const WAIT: Duration = Duration::from_secs(600);
/// The message when no valid hub address is set (REQ-HSI-001.A2).
pub const ADDRESS_NEEDED: &str = "Set the market data hub address first.";

/// What the page shows of the session: never a token.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct HubSessionView {
    pub signed_in: bool,
    /// The hub the session belongs to.
    pub address: Option<String>,
    /// The hub's id of the user (`sub`): account sync keeps its state per user (ASYNC-DOC REQ-ASYNC-001).
    pub user_id: Option<String>,
    pub email: Option<String>,
    pub name: Option<String>,
    /// The scopes the hub granted (REQ-HSI-006).
    pub scopes: Vec<String>,
    /// False: the credential store refused it, the session lasts until the app closes (REQ-HSI-004.A2).
    pub persisted: bool,
    /// Why the app is signed out, when the hub ended the session (REQ-HSI-005.A4).
    pub message: Option<String>,
}

/// The session changed (sign-in, sign-out, account switch, ended by the hub): every window updates.
#[derive(Clone, Debug, Serialize, Deserialize, specta::Type, Event)]
pub struct HubSessionChanged {
    pub session: HubSessionView,
}

/// Where the session is kept between runs.
pub trait Vault: Send + Sync {
    fn get(&self) -> Result<Option<String>, String>;
    fn set(&self, value: &str) -> Result<(), String>;
    fn delete(&self) -> Result<(), String>;
}

/// The OS keychain, under the app's identifier.
struct Keychain(String);

impl Keychain {
    fn entry(&self) -> Result<keyring::Entry, String> {
        keyring::Entry::new(&self.0, ACCOUNT).map_err(|e| e.to_string())
    }
}

impl Vault for Keychain {
    fn get(&self) -> Result<Option<String>, String> {
        match self.entry()?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
    fn set(&self, value: &str) -> Result<(), String> {
        self.entry()?.set_password(value).map_err(|e| e.to_string())
    }
    fn delete(&self) -> Result<(), String> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// The stored form of a session.
#[derive(Serialize, Deserialize)]
struct Saved {
    address: String,
    token_endpoint: String,
    revocation_endpoint: Option<String>,
    tokens: Tokens,
    user: UserInfo,
}

struct Session {
    address: String,
    grant: Grant,
    user: UserInfo,
    /// The granted scopes, kept beside the grant's tokens for the synchronous view.
    scope: Mutex<String>,
}

/// Why a hub request was not answered.
#[derive(Debug)]
pub enum SendError {
    /// Neither a session for this hub nor a pasted token.
    NotConfigured,
    /// The hub ended the session: the app is now signed out (REQ-HSI-005.A4, REQ-HSI-007.A3).
    Ended,
    /// The hub could not be reached.
    Unreachable,
}

type Notifier = Box<dyn Fn(&HubSessionView) + Send + Sync>;

/// The app's one hub session and its sign-in in progress.
pub struct Hub {
    vault: Box<dyn Vault>,
    notify: Notifier,
    session: Mutex<Option<Arc<Session>>>,
    persisted: AtomicBool,
    message: Mutex<Option<String>>,
    /// The sign-in in progress: its number and what ends it (REQ-HSI-003).
    attempt: Mutex<(u64, Option<Arc<Notify>>)>,
    me: Weak<Hub>,
}

impl Hub {
    pub fn new(vault: Box<dyn Vault>, notify: Notifier) -> Arc<Self> {
        Arc::new_cyclic(|me| Hub {
            vault,
            notify,
            session: Mutex::new(None),
            persisted: AtomicBool::new(true),
            message: Mutex::new(None),
            attempt: Mutex::new((0, None)),
            me: me.clone(),
        })
    }

    /// The session saved by an earlier run (REQ-HSI-004.A1).
    pub fn restore(&self) {
        let saved = match self.vault.get() {
            Ok(Some(v)) => serde_json::from_str::<Saved>(&v).ok(),
            Ok(None) => None,
            Err(e) => {
                eprintln!("[hub] session not read from the credential store: {e}");
                None
            }
        };
        if let Some(s) = saved {
            let session = self.session_of(s.address, s.token_endpoint, s.revocation_endpoint, s.tokens, s.user);
            *self.session.locked() = Some(session);
        }
    }

    fn session_of(&self, address: String, token_endpoint: String, revocation_endpoint: Option<String>, tokens: Tokens, user: UserInfo) -> Arc<Session> {
        let me = self.me.clone();
        let owner = address.clone();
        let scope = tokens.scope.clone();
        let grant = Grant::from_endpoints(
            token_endpoint,
            revocation_endpoint,
            hub_oauth::DESKTOP_CLIENT,
            tokens,
            Box::new(move |t: &Tokens| {
                if let Some(hub) = me.upgrade() {
                    hub.refreshed(&owner, t);
                }
            }),
        );
        Arc::new(Session { address, grant, user, scope: Mutex::new(scope) })
    }

    /// A refresh brought new tokens: keep them (REQ-HSI-005.A1).
    fn refreshed(&self, address: &str, t: &Tokens) {
        let Some(s) = self.current().filter(|s| s.address == address) else { return };
        let changed = {
            let mut scope = s.scope.locked();
            let changed = *scope != t.scope;
            *scope = t.scope.clone();
            changed
        };
        self.save(&s, t);
        if changed {
            self.changed();
        }
    }

    fn save(&self, s: &Session, t: &Tokens) {
        let saved = Saved {
            address: s.address.clone(),
            token_endpoint: s.grant.token_endpoint.clone(),
            revocation_endpoint: s.grant.revocation_endpoint.clone(),
            tokens: t.clone(),
            user: s.user.clone(),
        };
        let json = serde_json::to_string(&saved).unwrap_or_default();
        let ok = match self.vault.set(&json) {
            Ok(()) => true,
            Err(e) => {
                eprintln!("[hub] session kept until the app closes: the credential store refused it ({e})");
                false
            }
        };
        self.persisted.store(ok, Ordering::SeqCst);
    }

    fn current(&self) -> Option<Arc<Session>> {
        self.session.locked().clone()
    }

    fn session_for(&self, address: &str) -> Option<Arc<Session>> {
        let address = address.trim_end_matches('/');
        self.current().filter(|s| s.address == address)
    }

    pub fn signed_in_to(&self, address: &str) -> bool {
        self.session_for(address).is_some()
    }

    /// The session for `address` was granted `scope` (REQ-HSI-006).
    pub fn has_scope(&self, address: &str, scope: &str) -> bool {
        self.session_for(address).is_some_and(|s| hub_oauth::has_scope(&s.scope.locked(), scope))
    }

    pub fn view(&self) -> HubSessionView {
        match self.current() {
            Some(s) => HubSessionView {
                signed_in: true,
                address: Some(s.address.clone()),
                user_id: Some(s.user.sub.clone()).filter(|u| !u.is_empty()),
                email: Some(s.user.email.clone()).filter(|e| !e.is_empty()),
                name: Some(s.user.name.clone()).filter(|n| !n.is_empty()),
                scopes: s.scope.locked().split_whitespace().map(str::to_string).collect(),
                persisted: self.persisted.load(Ordering::SeqCst),
                message: None,
            },
            None => HubSessionView { persisted: true, message: self.message.locked().clone(), ..Default::default() },
        }
    }

    fn changed(&self) {
        (self.notify)(&self.view());
    }

    // --- sign-in (REQ-HSI-001..003)

    /// A new sign-in: it ends the one waiting (REQ-HSI-003).
    fn begin(&self) -> (u64, Arc<Notify>) {
        let mut a = self.attempt.locked();
        a.0 += 1;
        if let Some(old) = a.1.take() {
            old.notify_one();
        }
        let n = Arc::new(Notify::new());
        a.1 = Some(n.clone());
        (a.0, n)
    }

    fn still(&self, id: u64) -> Result<(), String> {
        if self.attempt.locked().0 == id {
            Ok(())
        } else {
            Err(CANCELLED.into())
        }
    }

    /// Ends the sign-in waiting, at once: its port closes (REQ-HSI-003.A3).
    pub fn cancel(&self) {
        let mut a = self.attempt.locked();
        a.0 += 1;
        if let Some(n) = a.1.take() {
            n.notify_one();
        }
    }

    /// Signs in at `address`: `open` opens the authorize URL in the system browser. Errors are the user's message,
    /// or `cancelled` (no message).
    pub async fn sign_in(&self, address: &str, open: impl FnOnce(&str) -> Result<(), String>) -> Result<HubSessionView, String> {
        let address = crate::hub::checked_address(address).ok_or(ADDRESS_NEEDED)?;
        let (id, stop) = self.begin();
        let result = self.run_sign_in(id, &stop, &address, open).await;
        let mut a = self.attempt.locked();
        if a.0 == id {
            a.1 = None;
        }
        result
    }

    async fn run_sign_in(&self, id: u64, stop: &Notify, address: &str, open: impl FnOnce(&str) -> Result<(), String>) -> Result<HubSessionView, String> {
        let m = tokio::select! {
            m = hub_oauth::metadata(address) => m.map_err(|e| e.to_string())?,
            _ = stop.notified() => return Err(CANCELLED.into()),
        };
        // Another hub's session ends first: none of its tokens goes to this one (REQ-HSI-001.A4).
        if self.current().is_some_and(|s| s.address != address) {
            self.sign_out().await;
        }
        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let redirect = format!("http://127.0.0.1:{port}/hub-auth");
        let p = hub_oauth::pkce();
        self.still(id)?;
        open(&hub_oauth::authorize_url(&m, hub_oauth::DESKTOP_CLIENT, &redirect, hub_oauth::DESKTOP_SCOPES, &p))?;
        let query = tokio::select! {
            q = wait(&listener, &p.state) => q?,
            _ = tokio::time::sleep(WAIT) => return Err(NOT_COMPLETED.into()),
            _ = stop.notified() => return Err(CANCELLED.into()),
        };
        drop(listener);
        self.still(id)?;
        let code = hub_oauth::code_of(&query, &p.state)?;
        let tokens = hub_oauth::redeem(&m, hub_oauth::DESKTOP_CLIENT, &code, &p.verifier, &redirect).await.map_err(|_| NOT_COMPLETED.to_string())?;
        // The account shown in Settings; the session works without it.
        let user = hub_oauth::userinfo(address, &tokens.access).await.unwrap_or_default();
        self.establish(address, &m, tokens, user);
        Ok(self.view())
    }

    fn establish(&self, address: &str, m: &Metadata, tokens: Tokens, user: UserInfo) {
        let s = self.session_of(address.to_string(), m.token_endpoint.clone(), m.revocation_endpoint.clone(), tokens.clone(), user);
        self.save(&s, &tokens);
        *self.message.locked() = None;
        *self.session.locked() = Some(s);
        self.changed();
    }

    // --- sign-out (REQ-HSI-007)

    /// Forgets the session here at once, then revokes it at the hub (at most 5 seconds; the hub unreachable
    /// changes nothing here).
    pub async fn sign_out(&self) -> HubSessionView {
        let gone = self.forget(None);
        if let Some(s) = gone {
            if let Err(e) = tokio::time::timeout(Duration::from_secs(5), s.grant.revoke()).await.unwrap_or(Err(hub_oauth::OAuthError::Network)) {
                eprintln!("[hub] the hub did not confirm the sign-out: {e}");
            }
        }
        self.view()
    }

    /// Ends the session here (no hub call), with `message` shown in Settings.
    fn forget(&self, message: Option<&str>) -> Option<Arc<Session>> {
        let gone = self.session.locked().take();
        if let Err(e) = self.vault.delete() {
            eprintln!("[hub] session not removed from the credential store: {e}");
        }
        self.persisted.store(true, Ordering::SeqCst);
        *self.message.locked() = message.map(str::to_string);
        if gone.is_some() {
            self.changed();
        }
        gone
    }

    /// The hub ended `s` (refresh answered `invalid_grant`): signed out with the message (REQ-HSI-005.A4).
    fn ended(&self, s: &Arc<Session>) {
        let same = self.current().is_some_and(|c| Arc::ptr_eq(&c, s));
        if same {
            self.forget(Some(SESSION_ENDED));
        }
    }

    // --- hub calls (REQ-HSI-005, REQ-HSI-008)

    /// The token of the next call to `address`: the session's while signed in to it, else the pasted one.
    pub async fn bearer(&self, address: &str, pasted: Option<&str>) -> Option<String> {
        if let Some(s) = self.session_for(address) {
            return match s.grant.access().await {
                Ok(t) => Some(t),
                Err(_) => {
                    self.ended(&s);
                    None
                }
            };
        }
        pasted.filter(|t| !t.is_empty()).map(str::to_string)
    }

    /// The token after a `401` answered to `used`: refreshed, or None (signed out; no pasted token instead,
    /// REQ-HSI-008.A4).
    pub async fn bearer_after_401(&self, address: &str, used: &str) -> Option<String> {
        let s = self.session_for(address)?;
        match s.grant.refreshed_after(used).await {
            Ok(t) => Some(t),
            Err(GrantError::Ended) => {
                self.ended(&s);
                None
            }
            Err(GrantError::Network) => None,
        }
    }

    /// A hub request with the session's token (or the pasted one while signed out).
    pub async fn send(&self, address: &str, pasted: Option<&str>, build: impl Fn(&str) -> RequestBuilder) -> Result<Response, SendError> {
        if let Some(s) = self.session_for(address) {
            return match s.grant.send(&build).await {
                Ok(r) => r.map_err(|_| SendError::Unreachable),
                Err(GrantError::Ended) => {
                    self.ended(&s);
                    Err(SendError::Ended)
                }
                Err(GrantError::Network) => Err(SendError::Unreachable),
            };
        }
        match pasted.filter(|t| !t.is_empty()) {
            Some(t) => build(t).send().await.map_err(|_| SendError::Unreachable),
            None => Err(SendError::NotConfigured),
        }
    }

    /// The hub address changed (Settings): a session of another hub ends (REQ-HSI-001.A4).
    pub async fn address_changed(&self, address: Option<&str>) {
        if self.current().is_some_and(|s| Some(s.address.as_str()) != address) {
            self.sign_out().await;
        }
    }
}

/// The browser's answer on the loopback address: the query of the first `/hub-auth` request. Other requests (the
/// tab icon) get `404` and the wait goes on (REQ-HSI-002).
async fn wait(listener: &TcpListener, state: &str) -> Result<String, String> {
    loop {
        let (mut socket, _) = listener.accept().await.map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; 8192];
        let n = match tokio::time::timeout(Duration::from_secs(5), socket.read(&mut buf)).await {
            Ok(Ok(n)) => n,
            _ => continue,
        };
        let head = String::from_utf8_lossy(&buf[..n]);
        let target = head.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("");
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        if path == "/hub-auth" {
            let ok = hub_oauth::code_of(query, state).is_ok();
            let _ = socket.write_all(page(ok).as_bytes()).await;
            let _ = socket.shutdown().await;
            return Ok(query.to_string());
        }
        let _ = socket.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
    }
}

/// The browser tab's page: neither the code nor a token is in it.
fn page(ok: bool) -> String {
    let (title, text) = if ok {
        ("Signed in", "You are signed in to your market data hub. You can close this tab and return to OpenTrader.")
    } else {
        ("Sign-in not completed", "The sign-in did not complete. You can close this tab and try again from OpenTrader.")
    };
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title><style>body{{font:15px system-ui,sans-serif;\
         background:#131722;color:#d1d4dc;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0}}\
         main{{max-width:420px;padding:32px;background:#1e222d;border-radius:8px}}h1{{font-size:20px;margin:0 0 12px}}</style>\
         </head><body><main><h1>{title}</h1><p>{text}</p></main></body></html>"
    );
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

// --- the app's hub, and what other modules call

static HUB: OnceLock<Arc<Hub>> = OnceLock::new();

/// At start: the keychain under the app's identifier, the saved session, and the event to every window.
pub fn init(app: &AppHandle) {
    let handle = app.clone();
    let hub = Hub::new(
        Box::new(Keychain(app.config().identifier.clone())),
        Box::new(move |v| {
            crate::hub::session_changed();
            // A new account reads its own India screener state (REQ-INHUB-013).
            crate::hub_screener::session_changed(v.signed_in.then(|| format!("{}:{}", v.address.clone().unwrap_or_default(), v.user_id.clone().or(v.email.clone()).unwrap_or_default())));
            let _ = HubSessionChanged { session: v.clone() }.emit(&handle);
        }),
    );
    hub.restore();
    let _ = HUB.set(hub);
}

fn hub() -> Option<&'static Arc<Hub>> {
    HUB.get()
}

/// The app's hub session, for the callers that pass it on (`send_via`).
pub(crate) fn current() -> Option<&'static Arc<Hub>> {
    hub()
}

/// The app's hub in a test without the app (hub_e2e.rs): set once.
#[cfg(test)]
pub(crate) fn install_for_tests(h: Arc<Hub>) {
    let _ = HUB.set(h);
}

/// Whether the app is signed in to the hub at `address`.
/// The signed-in account at `address` (the hub's `sub`, else the e-mail), None when signed out of it.
pub fn account_of(address: &str) -> Option<String> {
    let v = hub()?.view();
    (v.signed_in && v.address.as_deref() == Some(address)).then(|| v.user_id.or(v.email)).flatten()
}

pub fn signed_in_to(address: &str) -> bool {
    hub().is_some_and(|h| h.signed_in_to(address))
}

/// Whether the session at `address` was granted `scope`, e.g. `stream:rt` before opening the hub's real-time stream
/// (REQ-HSI-006.A3: without it, the app polls snapshots).
pub fn has_scope(address: &str, scope: &str) -> bool {
    hub().is_some_and(|h| h.has_scope(address, scope))
}

/// A hub request to `address` with the session's token, or `pasted` while signed out (REQ-HSI-008).
pub async fn send(address: &str, pasted: Option<&str>, build: impl Fn(&str) -> RequestBuilder) -> Result<Response, SendError> {
    send_via(hub().map(|h| &**h), address, pasted, build).await
}

/// `send` with the given hub session (the app's, or a test's); None: the pasted token alone.
pub async fn send_via(hub: Option<&Hub>, address: &str, pasted: Option<&str>, build: impl Fn(&str) -> RequestBuilder) -> Result<Response, SendError> {
    match hub {
        Some(h) => h.send(address, pasted, build).await,
        None => match pasted.filter(|t| !t.is_empty()) {
            Some(t) => build(t).send().await.map_err(|_| SendError::Unreachable),
            None => Err(SendError::NotConfigured),
        },
    }
}

/// The token for a hub call to `address`: the session's (refreshed when due), else `pasted`.
pub async fn bearer(address: &str, pasted: Option<&str>) -> Option<String> {
    match hub() {
        Some(h) => h.bearer(address, pasted).await,
        None => pasted.filter(|t| !t.is_empty()).map(str::to_string),
    }
}

/// The hub address of Settings changed (`hub_use_market`).
pub fn address_changed(address: Option<String>) {
    if let Some(h) = hub().cloned() {
        tauri::async_runtime::spawn(async move { h.address_changed(address.as_deref()).await });
    }
}

// --- commands

/// The session as Settings shows it.
#[tauri::command]
#[specta::specta]
pub fn hub_session_get() -> HubSessionView {
    hub().map(|h| h.view()).unwrap_or_default()
}

/// Signs in at `address` in the system browser. A second call while one waits starts it over (REQ-HSI-003). The
/// error is the message to show, or `cancelled`.
#[tauri::command]
#[specta::specta]
pub async fn hub_sign_in(app: AppHandle, address: String) -> Result<HubSessionView, String> {
    use tauri_plugin_opener::OpenerExt as _;
    let h = hub().ok_or("not ready")?.clone();
    h.sign_in(&address, |url| {
        // A driven GUI test completes the sign-in itself (debug builds, scripts/desktop-e2e).
        #[cfg(debug_assertions)]
        if crate::e2e_driver::capture_url(url) {
            return Ok(());
        }
        app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
    })
    .await
}

/// Ends the sign-in waiting for the browser.
#[tauri::command]
#[specta::specta]
pub fn hub_sign_in_cancel() {
    if let Some(h) = hub() {
        h.cancel();
    }
}

/// Signs out: revoked at the hub, forgotten here, every window told (REQ-HSI-007).
#[tauri::command]
#[specta::specta]
pub async fn hub_sign_out() -> HubSessionView {
    match hub() {
        Some(h) => h.clone().sign_out().await,
        None => HubSessionView::default(),
    }
}

/// `Authorization` header value for a hub request the page makes itself to `address`: the session's token, else the
/// pasted one, else none (REQ-HSI-008).
#[tauri::command]
#[specta::specta]
pub async fn hub_auth_header(app: AppHandle, address: String) -> Option<String> {
    let address = crate::hub::checked_address(&address)?;
    let pasted = crate::hub::token(&app);
    bearer(&address, pasted.as_deref()).await.map(|t| format!("Bearer {t}"))
}

/// After the hub answered `401` to `used` (the header value sent): the header to retry with once, or none (the
/// session ended: the app is signed out; no pasted token is used instead).
#[tauri::command]
#[specta::specta]
pub async fn hub_auth_retry(address: String, used: String) -> Option<String> {
    let address = crate::hub::checked_address(&address)?;
    let used = used.strip_prefix("Bearer ").unwrap_or(&used);
    hub()?.bearer_after_401(&address, used).await.map(|t| format!("Bearer {t}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::{Form, State};
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::{IntoResponse, Response as AxResponse};
    use axum::routing::{get, post};
    use axum::{Json, Router};
    use std::collections::HashMap;
    use std::sync::atomic::AtomicUsize;

    /// A hub on this computer: metadata, token (code and refresh), userinfo, revoke, and one Market API route that
    /// takes only the current access token.
    #[derive(Default)]
    struct Stub {
        addr: Mutex<String>,
        token_requests: AtomicUsize,
        forms: Mutex<Vec<HashMap<String, String>>>,
        revoked: Mutex<Vec<HashMap<String, String>>>,
        /// The access token the market route takes; `n` makes each new one distinct.
        valid: Mutex<String>,
        n: AtomicUsize,
        /// What the token endpoint answers a refresh: None = new tokens.
        refresh_fails: Mutex<Option<(u16, &'static str)>>,
        scope: Mutex<String>,
        expires_in: Mutex<i64>,
        market_auth: Mutex<Vec<String>>,
        delay_ms: Mutex<u64>,
    }

    async fn metadata(State(s): State<Arc<Stub>>) -> AxResponse {
        let a = s.addr.locked().clone();
        Json(serde_json::json!({
            "issuer": a, "authorization_endpoint": format!("{a}/oauth/authorize"), "token_endpoint": format!("{a}/oauth/token"),
            "revocation_endpoint": format!("{a}/oauth/revoke")
        }))
        .into_response()
    }

    async fn token(State(s): State<Arc<Stub>>, Form(f): Form<HashMap<String, String>>) -> AxResponse {
        s.token_requests.fetch_add(1, Ordering::SeqCst);
        let delay = *s.delay_ms.locked();
        tokio::time::sleep(Duration::from_millis(delay)).await;
        let refresh = f.get("grant_type").map(String::as_str) == Some("refresh_token");
        s.forms.locked().push(f);
        if refresh {
            if let Some((status, code)) = *s.refresh_fails.locked() {
                return (StatusCode::from_u16(status).unwrap(), Json(serde_json::json!({"error": code}))).into_response();
            }
        }
        let n = s.n.fetch_add(1, Ordering::SeqCst);
        let access = format!("mdh_live_access{n}");
        *s.valid.locked() = access.clone();
        Json(serde_json::json!({
            "access_token": access, "refresh_token": format!("mdh_refresh_{n}"), "token_type": "Bearer",
            "expires_in": *s.expires_in.locked(), "scope": s.scope.locked().clone()
        }))
        .into_response()
    }

    async fn userinfo() -> AxResponse {
        Json(serde_json::json!({"sub": "7", "email": "asha@example.com", "name": "Asha", "role": "user", "scopes": [], "markets": ["IN"]})).into_response()
    }

    async fn revoke(State(s): State<Arc<Stub>>, Form(f): Form<HashMap<String, String>>) -> AxResponse {
        s.revoked.locked().push(f);
        StatusCode::OK.into_response()
    }

    async fn market(State(s): State<Arc<Stub>>, h: HeaderMap) -> AxResponse {
        let auth = h.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        s.market_auth.locked().push(auth.clone());
        if auth == format!("Bearer {}", s.valid.locked()) {
            Json(serde_json::json!({"ok": true})).into_response()
        } else {
            (StatusCode::UNAUTHORIZED, Json(serde_json::json!({"error": {"code": "token_expired", "message": "x"}}))).into_response()
        }
    }

    /// `POST /v1/app-events` (USEC-DOC): records the header and body; `429` with `Retry-After` for a body holding "busy".
    async fn app_events(State(s): State<Arc<Stub>>, h: HeaderMap, body: String) -> AxResponse {
        let auth = h.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        s.market_auth.locked().push(format!("{auth} {body}"));
        if body.contains("busy") {
            return (StatusCode::TOO_MANY_REQUESTS, [("retry-after", "120")], "").into_response();
        }
        (StatusCode::ACCEPTED, Json(serde_json::json!({"accepted": 1, "dropped": 0}))).into_response()
    }

    async fn stub_hub() -> (String, Arc<Stub>) {
        let s = Arc::new(Stub { scope: Mutex::new("rest:read sync:rw community:rw".into()), expires_in: Mutex::new(3600), ..Default::default() });
        let app = Router::new()
            .route("/.well-known/oauth-authorization-server", get(metadata))
            .route("/oauth/token", post(token))
            .route("/oauth/userinfo", get(userinfo))
            .route("/oauth/revoke", post(revoke))
            .route("/market/v1/tickers", get(market))
            .route("/v1/app-events", post(app_events))
            .route("/v1/listings/{listing}/fundamentals/company", get(market))
            .route("/v1/fundamentals/companies", get(market))
            .with_state(s.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        *s.addr.locked() = addr.clone();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (addr, s)
    }

    #[derive(Default)]
    struct MemVault {
        value: Mutex<Option<String>>,
        broken: bool,
    }

    impl Vault for Arc<MemVault> {
        fn get(&self) -> Result<Option<String>, String> {
            if self.broken {
                return Err("no store".into());
            }
            Ok(self.value.locked().clone())
        }
        fn set(&self, v: &str) -> Result<(), String> {
            if self.broken {
                return Err("no store".into());
            }
            *self.value.locked() = Some(v.into());
            Ok(())
        }
        fn delete(&self) -> Result<(), String> {
            *self.value.locked() = None;
            Ok(())
        }
    }

    fn hub_with(vault: Arc<MemVault>) -> (Arc<Hub>, Arc<Mutex<Vec<HubSessionView>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s2 = seen.clone();
        (Hub::new(Box::new(vault), Box::new(move |v| s2.locked().push(v.clone()))), seen)
    }

    /// The browser: the authorize URLs `open` was given, one at a time.
    fn browser() -> (impl Fn() -> Box<dyn FnOnce(&str) -> Result<(), String> + Send>, tokio::sync::mpsc::UnboundedReceiver<String>) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        (
            move || {
                let tx = tx.clone();
                Box::new(move |u: &str| {
                    tx.send(u.to_string()).unwrap();
                    Ok(())
                }) as Box<dyn FnOnce(&str) -> Result<(), String> + Send>
            },
            rx,
        )
    }

    fn param(url: &str, k: &str) -> String {
        reqwest::Url::parse(url).unwrap().query_pairs().find(|(a, _)| a == k).map(|(_, v)| v.into_owned()).unwrap_or_default()
    }

    /// The browser comes back with `query`: the page it gets.
    async fn answer(authorize: &str, query: &str) -> Result<String, reqwest::Error> {
        let redirect = param(authorize, "redirect_uri");
        reqwest::get(format!("{redirect}?{query}")).await?.text().await
    }

    async fn signed_in(addr: &str, hub: &Arc<Hub>) -> HubSessionView {
        let (open, mut rx) = browser();
        let h = hub.clone();
        let a = addr.to_string();
        let task = tokio::spawn(async move { h.sign_in(&a, open()).await });
        let url = rx.recv().await.unwrap();
        answer(&url, &format!("code=c1&state={}", param(&url, "state"))).await.unwrap();
        task.await.unwrap().unwrap()
    }

    // specs/hub-sign-in.md REQ-HSI-001.A1, REQ-HSI-002.A1, REQ-HSI-006.A1, REQ-HSI-004.A1
    #[tokio::test]
    async fn signs_in_through_the_loopback_address() {
        let (addr, stub) = stub_hub().await;
        let vault = Arc::new(MemVault::default());
        let (hub, seen) = hub_with(vault.clone());
        let (open, mut rx) = browser();
        let h = hub.clone();
        let a = addr.clone();
        let task = tokio::spawn(async move { h.sign_in(&a, open()).await });
        let url = rx.recv().await.unwrap();
        assert!(url.starts_with(&format!("{addr}/oauth/authorize?")), "{url}");
        assert_eq!(param(&url, "client_id"), "opentrader-desktop");
        assert_eq!(param(&url, "response_type"), "code");
        assert_eq!(param(&url, "code_challenge_method"), "S256");
        assert_eq!(param(&url, "scope"), "rest:read sync:rw community:rw stream:rt");
        assert!(!param(&url, "code_challenge").is_empty() && !param(&url, "state").is_empty());
        let redirect = param(&url, "redirect_uri");
        assert!(redirect.starts_with("http://127.0.0.1:") && redirect.ends_with("/hub-auth"), "{redirect}");

        // the tab icon: 404, the wait goes on
        let icon = reqwest::get(redirect.replace("/hub-auth", "/favicon.ico")).await.unwrap();
        assert_eq!(icon.status(), 404);
        let page = answer(&url, &format!("code=thecode&state={}", param(&url, "state"))).await.unwrap();
        assert!(page.contains("Signed in") && !page.contains("thecode") && !page.contains("mdh_"), "{page}");
        let v = task.await.unwrap().unwrap();
        assert!(v.signed_in && v.persisted);
        assert_eq!(v.email.as_deref(), Some("asha@example.com"));
        assert_eq!(v.scopes, ["rest:read", "sync:rw", "community:rw"]);
        // REQ-HSI-006.A3: no stream:rt granted, so no real-time stream (the snapshots are polled)
        assert!(hub.has_scope(&addr, "rest:read") && !hub.has_scope(&addr, "stream:rt"));
        assert!(!hub.has_scope("https://other.example", "rest:read"));
        assert_eq!(seen.locked().len(), 1, "the windows were told");

        let form = stub.forms.locked()[0].clone();
        assert_eq!(form["grant_type"], "authorization_code");
        assert_eq!(form["code"], "thecode");
        assert_eq!(form["client_id"], "opentrader-desktop");
        assert_eq!(form["redirect_uri"], redirect);
        assert!(!form["code_verifier"].is_empty());
        // REQ-HSI-002.A4: the port is closed after the answer
        assert!(reqwest::get(&redirect).await.is_err());

        // A restart: the session comes back from the store
        let (again, _) = hub_with(vault.clone());
        again.restore();
        assert!(again.view().signed_in);
        assert_eq!(again.bearer(&addr, Some("pasted")).await.as_deref(), Some("mdh_live_access0"));
    }

    // REQ-HSI-001.A3
    #[tokio::test]
    async fn an_address_that_is_not_a_hub_opens_no_browser() {
        // answers its metadata with another issuer
        let (addr, stub) = stub_hub().await;
        *stub.addr.locked() = "https://elsewhere.example".into();
        let (hub, _) = hub_with(Arc::new(MemVault::default()));
        let (open, mut rx) = browser();
        assert_eq!(hub.sign_in(&addr, open()).await.unwrap_err(), "This address is not a market data hub");
        assert!(rx.try_recv().is_err());
        // nothing answering at all
        let (open2, _rx2) = browser();
        assert_eq!(hub.sign_in("http://127.0.0.1:9", open2()).await.unwrap_err(), "This address is not a market data hub");
        // REQ-HSI-001.A2: no address, or one refused
        for bad in ["", "http://hub.example.com"] {
            let (o, _r) = browser();
            assert_eq!(hub.sign_in(bad, o()).await.unwrap_err(), ADDRESS_NEEDED);
        }
    }

    // REQ-HSI-002.A2, A3
    #[tokio::test]
    async fn a_wrong_or_refused_answer_redeems_nothing() {
        let (addr, stub) = stub_hub().await;
        let (hub, _) = hub_with(Arc::new(MemVault::default()));
        for (query, want) in [
            ("code=c&state=forged".to_string(), "The sign-in answer doesn't match. Try again."),
            ("error=access_denied&state={s}".to_string(), "cancelled"),
            ("error=server_error&state={s}".to_string(), "The sign-in did not complete."),
        ] {
            let (open, mut rx) = browser();
            let h = hub.clone();
            let a = addr.clone();
            let task = tokio::spawn(async move { h.sign_in(&a, open()).await });
            let url = rx.recv().await.unwrap();
            let _ = answer(&url, &query.replace("{s}", &param(&url, "state"))).await;
            assert_eq!(task.await.unwrap().unwrap_err(), want);
        }
        assert_eq!(stub.token_requests.load(Ordering::SeqCst), 0);
        assert!(!hub.view().signed_in);
    }

    // REQ-HSI-003.A1, A2, A3
    #[tokio::test]
    async fn a_second_click_starts_over_and_cancel_ends_at_once() {
        let (addr, stub) = stub_hub().await;
        let (hub, _) = hub_with(Arc::new(MemVault::default()));
        let (open, mut rx) = browser();
        let (h, a) = (hub.clone(), addr.clone());
        let o1 = open();
        let first = tokio::spawn(async move { h.sign_in(&a, o1).await });
        let url1 = rx.recv().await.unwrap();
        let (h, a) = (hub.clone(), addr.clone());
        let o2 = open();
        let second = tokio::spawn(async move { h.sign_in(&a, o2).await });
        assert_eq!(first.await.unwrap().unwrap_err(), "cancelled");
        let url2 = rx.recv().await.unwrap();
        assert_ne!(param(&url1, "state"), param(&url2, "state"));
        assert_ne!(param(&url1, "redirect_uri"), param(&url2, "redirect_uri"));
        // the first sign-in's port is closed: its code never reaches the token endpoint
        assert!(answer(&url1, &format!("code=old&state={}", param(&url1, "state"))).await.is_err());
        answer(&url2, &format!("code=new&state={}", param(&url2, "state"))).await.unwrap();
        assert!(second.await.unwrap().unwrap().signed_in);
        let codes: Vec<String> = stub.forms.locked().iter().map(|f| f["code"].clone()).collect();
        assert_eq!(codes, ["new"]);

        // Cancel while waiting
        let (h, a) = (hub.clone(), addr.clone());
        let o3 = open();
        let third = tokio::spawn(async move { h.sign_in(&a, o3).await });
        let url3 = rx.recv().await.unwrap();
        hub.cancel();
        assert_eq!(third.await.unwrap().unwrap_err(), "cancelled");
        assert!(reqwest::get(param(&url3, "redirect_uri")).await.is_err(), "the port is closed");
    }

    // REQ-HSI-004.A2
    #[tokio::test]
    async fn without_a_credential_store_the_session_lasts_until_the_app_closes() {
        let (addr, _stub) = stub_hub().await;
        let vault = Arc::new(MemVault { broken: true, ..Default::default() });
        let (hub, _) = hub_with(vault.clone());
        let v = signed_in(&addr, &hub).await;
        assert!(v.signed_in && !v.persisted);
        let (again, _) = hub_with(vault);
        again.restore();
        assert!(!again.view().signed_in);
    }

    // REQ-HSI-004.A1, A4: what is stored and shown holds no token outside the credential store
    #[tokio::test]
    async fn the_view_and_events_hold_no_token() {
        let (addr, _stub) = stub_hub().await;
        let (hub, seen) = hub_with(Arc::new(MemVault::default()));
        signed_in(&addr, &hub).await;
        let shown = serde_json::to_string(&(hub.view(), seen.locked().clone())).unwrap();
        assert!(!shown.contains("mdh_"), "{shown}");
    }

    // REQ-HSI-005.A1
    #[tokio::test]
    async fn a_token_near_its_expiry_is_refreshed_before_the_call() {
        let (addr, stub) = stub_hub().await;
        *stub.expires_in.locked() = 240;
        let vault = Arc::new(MemVault::default());
        let (hub, _) = hub_with(vault.clone());
        signed_in(&addr, &hub).await;
        let r = hub.send(&addr, None, |t| reqwest::Client::new().get(format!("{addr}/market/v1/tickers")).bearer_auth(t)).await.unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(stub.forms.locked()[1]["grant_type"], "refresh_token");
        assert_eq!(stub.forms.locked()[1]["refresh_token"], "mdh_refresh_0");
        assert_eq!(*stub.market_auth.locked(), ["Bearer mdh_live_access1"]);
        assert!(vault.value.locked().as_deref().unwrap().contains("mdh_live_access1"), "the new tokens are stored");
    }

    // REQ-HSI-005.A2: ten calls at once, as from three windows: one token request
    #[tokio::test]
    async fn one_refresh_for_many_calls() {
        let (addr, stub) = stub_hub().await;
        *stub.expires_in.locked() = 1;
        let (hub, _) = hub_with(Arc::new(MemVault::default()));
        signed_in(&addr, &hub).await;
        *stub.expires_in.locked() = 3600;
        *stub.delay_ms.locked() = 100;
        let before = stub.token_requests.load(Ordering::SeqCst);
        let calls = (0..10).map(|_| {
            let (h, a) = (hub.clone(), addr.clone());
            tokio::spawn(async move { h.send(&a, None, |t| reqwest::Client::new().get(format!("{a}/market/v1/tickers")).bearer_auth(t)).await.unwrap().status() })
        });
        for c in calls.collect::<Vec<_>>() {
            assert_eq!(c.await.unwrap(), 200);
        }
        assert_eq!(stub.token_requests.load(Ordering::SeqCst) - before, 1);
        assert!(stub.market_auth.locked().iter().all(|a| a == "Bearer mdh_live_access1"));
    }

    // REQ-HSI-005.A3, REQ-HSI-008.A4
    #[tokio::test]
    async fn a_401_is_retried_once_after_a_refresh() {
        let (addr, stub) = stub_hub().await;
        let (hub, _) = hub_with(Arc::new(MemVault::default()));
        signed_in(&addr, &hub).await;
        // the hub expired the token early
        *stub.valid.locked() = "something else".into();
        let r = hub.send(&addr, Some("mdh_pasted"), |t| reqwest::Client::new().get(format!("{addr}/market/v1/tickers")).bearer_auth(t)).await.unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(*stub.market_auth.locked(), ["Bearer mdh_live_access0", "Bearer mdh_live_access1"]);
        // a second 401 goes back to the caller: two requests, no third, never the pasted token
        stub.market_auth.locked().clear();
        let s2 = stub.clone();
        let r = hub
            .send(&addr, Some("mdh_pasted"), move |t| {
                *s2.valid.locked() = "never".into();
                reqwest::Client::new().get(format!("{}/market/v1/tickers", s2.addr.locked())).bearer_auth(t)
            })
            .await
            .unwrap();
        assert_eq!(r.status(), 401);
        assert_eq!(stub.market_auth.locked().len(), 2);
        assert!(stub.market_auth.locked().iter().all(|a| !a.contains("pasted")));
    }

    // REQ-HSI-005.A4, REQ-HSI-007.A3, REQ-HSI-008.A4
    #[tokio::test]
    async fn an_ended_grant_signs_out_and_a_timeout_keeps_the_session() {
        let (addr, stub) = stub_hub().await;
        let (hub, seen) = hub_with(Arc::new(MemVault::default()));
        signed_in(&addr, &hub).await;
        *stub.valid.locked() = "revoked by the admin".into();
        *stub.refresh_fails.locked() = Some((400, "invalid_grant"));
        let e = hub.send(&addr, Some("mdh_pasted"), |t| reqwest::Client::new().get(format!("{addr}/market/v1/tickers")).bearer_auth(t)).await.unwrap_err();
        assert!(matches!(e, SendError::Ended));
        let v = hub.view();
        assert!(!v.signed_in);
        assert_eq!(v.message.as_deref(), Some("Your hub session ended. Sign in again."));
        assert_eq!(seen.locked().last().unwrap().message.as_deref(), Some("Your hub session ended. Sign in again."));
        assert!(stub.market_auth.locked().iter().all(|a| !a.contains("pasted")), "no fallback within the call");
        // signed out now: the pasted token is used again (REQ-HSI-008.A2)
        assert_eq!(hub.bearer(&addr, Some("mdh_pasted")).await.as_deref(), Some("mdh_pasted"));

        // A refresh the network fails (the hub not answering): still signed in, the next call tries again
        let (addr2, stub2) = stub_hub().await;
        let (hub2, _) = hub_with(Arc::new(MemVault::default()));
        *stub2.expires_in.locked() = 1;
        signed_in(&addr2, &hub2).await;
        swap_endpoints(&hub2, "http://127.0.0.1:9/oauth/token", None).await;
        assert_eq!(hub2.bearer(&addr2, None).await.as_deref(), Some("mdh_live_access0"));
        assert!(hub2.view().signed_in);
    }

    /// Points the session's grant at other endpoints (a hub that stopped answering).
    async fn swap_endpoints(hub: &Arc<Hub>, token: &str, revoke: Option<&str>) {
        let s = hub.current().unwrap();
        let g = Grant::from_endpoints(token.into(), revoke.map(str::to_string), "opentrader-desktop", s.grant.tokens().await, Box::new(|_| {}));
        *hub.session.locked() = Some(Arc::new(Session { address: s.address.clone(), grant: g, user: s.user.clone(), scope: Mutex::new(String::new()) }));
    }

    // REQ-HSI-007.A1, A2; REQ-HSI-001.A4
    #[tokio::test]
    async fn sign_out_revokes_and_forgets() {
        let (addr, stub) = stub_hub().await;
        let vault = Arc::new(MemVault::default());
        let (hub, seen) = hub_with(vault.clone());
        signed_in(&addr, &hub).await;
        let v = hub.sign_out().await;
        assert!(!v.signed_in && v.message.is_none());
        let r = stub.revoked.locked()[0].clone();
        assert_eq!(r["token"], "mdh_refresh_0");
        assert_eq!(r["client_id"], "opentrader-desktop");
        assert!(vault.value.locked().is_none());
        assert!(!seen.locked().last().unwrap().signed_in);

        // the hub unreachable: signed out within 5 seconds, the old token never sent again
        let (addr2, stub2) = stub_hub().await;
        let (hub2, _) = hub_with(Arc::new(MemVault::default()));
        signed_in(&addr2, &hub2).await;
        let token_endpoint = format!("{addr2}/oauth/token");
        swap_endpoints(&hub2, &token_endpoint, Some("http://10.255.255.1:9/oauth/revoke")).await;
        let t0 = std::time::Instant::now();
        hub2.sign_out().await;
        assert!(t0.elapsed() < Duration::from_secs(6));
        assert_eq!(hub2.bearer(&addr2, None).await, None);
        let _ = stub2;

        // the address changed while signed in: revoked first, nothing of it for the new address
        let (addr3, stub3) = stub_hub().await;
        let (hub3, _) = hub_with(Arc::new(MemVault::default()));
        signed_in(&addr3, &hub3).await;
        hub3.address_changed(Some("https://new-hub.example")).await;
        assert!(!hub3.view().signed_in);
        assert_eq!(stub3.revoked.locked().len(), 1);
        assert_eq!(hub3.bearer("https://new-hub.example", None).await, None);
    }

    // REQ-HSI-008.A1, A2
    #[tokio::test]
    async fn the_session_comes_before_the_pasted_token() {
        let (addr, _stub) = stub_hub().await;
        let (hub, _) = hub_with(Arc::new(MemVault::default()));
        assert_eq!(hub.bearer(&addr, Some("mdh_pasted")).await.as_deref(), Some("mdh_pasted"));
        signed_in(&addr, &hub).await;
        assert_eq!(hub.bearer(&addr, Some("mdh_pasted")).await.as_deref(), Some("mdh_live_access0"));
        assert_eq!(hub.bearer("https://other.example", Some("mdh_pasted")).await.as_deref(), Some("mdh_pasted"), "another hub never gets the session's token");
        hub.sign_out().await;
        assert_eq!(hub.bearer(&addr, Some("mdh_pasted")).await.as_deref(), Some("mdh_pasted"));
        assert_eq!(hub.bearer(&addr, None).await, None);
        assert!(matches!(hub.send(&addr, None, |t| reqwest::Client::new().get(&addr).bearer_auth(t)).await, Err(SendError::NotConfigured)));
    }

    // specs/fundamentals-view.md REQ-FUND-VIEW-014.A1: signed in, the company page's calls carry the session's
    // token, not the pasted one; signed out, the pasted one.
    #[tokio::test]
    async fn the_session_token_reads_the_fundamentals() {
        let (addr, stub) = stub_hub().await;
        let (hub, _) = hub_with(Arc::new(MemVault::default()));
        signed_in(&addr, &hub).await;
        // The stub answers {"ok": true}: not a company, so the read fails as unreadable after the request was made.
        let e = crate::hub::fetch_via(Some(&hub), &addr, "mdh_pasted", "NSE:ABB").await.unwrap_err();
        assert_eq!(e.code, "unavailable");
        let e = crate::hub::fetch_companies_via(Some(&hub), &addr, "mdh_pasted").await.unwrap_err();
        assert_eq!(e.code, "unavailable");
        assert_eq!(*stub.market_auth.locked(), ["Bearer mdh_live_access0", "Bearer mdh_live_access0"]);
        hub.sign_out().await;
        let e = crate::hub::fetch_via(Some(&hub), &addr, "mdh_pasted", "NSE:ABB").await.unwrap_err();
        assert_eq!(e.code, "token_rejected");
        assert_eq!(stub.market_auth.locked().last().map(String::as_str), Some("Bearer mdh_pasted"));
        assert_eq!(crate::hub::fetch_via(Some(&hub), &addr, "", "NSE:ABB").await.unwrap_err().code, "signed_out");
    }

    // specs/usage-events.md REQ-USEC-002.A2: a batch goes with the session's token; with only a pasted token, nothing
    // is sent. REQ-USEC-006.A3: the hub's Retry-After reaches the page.
    #[tokio::test]
    async fn usage_events_go_with_the_session_token_only() {
        let (addr, stub) = stub_hub().await;
        let (hub, _) = hub_with(Arc::new(MemVault::default()));
        let body = r#"{"app_version":"0.4.42","os":"macOS","events":[]}"#.to_string();
        // signed out (a pasted token may exist in the keychain: never used here)
        assert_eq!(crate::app_events::post_on(&hub, &addr, body.clone()).await.status, 0);
        assert!(stub.market_auth.locked().is_empty());
        signed_in(&addr, &hub).await;
        let a = crate::app_events::post_on(&hub, &addr, body.clone()).await;
        assert_eq!(a.status, 202);
        assert_eq!(*stub.market_auth.locked(), [format!("Bearer mdh_live_access0 {body}")]);
        let busy = crate::app_events::post_on(&hub, &addr, r#"{"busy":1}"#.into()).await;
        assert_eq!((busy.status, busy.retry_after), (429, Some(120)));
        // a body over the hub's 64 KiB is not sent
        let big = crate::app_events::post_on(&hub, &addr, "x".repeat(65 * 1024)).await;
        assert_eq!(big.status, 0);
        assert_eq!(stub.market_auth.locked().len(), 2);
    }
}
