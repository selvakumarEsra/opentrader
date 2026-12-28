/*
 * Signing in to the owner's market data hub (specs/hub-sign-in.md, HSI-DOC): the OAuth 2.1 + PKCE client both the
 * desktop app (loopback redirect, `opentrader-desktop`) and the web server (its own `https` callback,
 * `opentrader-web`) use against the hub portal (market-data-hub specs/app-sign-in.md, ASI-DOC).
 *
 * What is here is the protocol and the one rule both share: a `Grant` holds a session's tokens and refreshes them
 * one at a time (REQ-HSI-005), because the hub revokes the whole grant when a replaced refresh token is presented
 * again. Where the tokens are kept (the keychain, the web server's memory) is the caller's.
 *
 * No token, code or verifier is ever put in an error, a log line or a `Debug` text.
 */
use crate::net::SharedClient;
use base64::Engine as _;
use reqwest::{RequestBuilder, Response, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static CLIENT: SharedClient = SharedClient::new(|b| b.connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(30)));

/// The desktop app's client at the hub (REQ-ASI-001).
pub const DESKTOP_CLIENT: &str = "opentrader-desktop";
/// The browser version's client at the hub, used by the web server (REQ-ASI-001, REQ-HSI-009).
pub const WEB_CLIENT: &str = "opentrader-web";
/// The scopes the desktop app asks for (REQ-HSI-006).
pub const DESKTOP_SCOPES: &str = "rest:read sync:rw community:rw stream:rt";
/// The web server asks for the same plus `web` (REQ-HSI-009).
pub const WEB_SCOPES: &str = "rest:read sync:rw community:rw stream:rt web";
/// An access token this close to its expiry is refreshed before a call (REQ-HSI-005).
pub const REFRESH_AHEAD_SECS: i64 = 5 * 60;

/// The messages the user sees (each one translated by the page).
pub const NOT_A_HUB: &str = "This address is not a market data hub";
pub const MISMATCH: &str = "The sign-in answer doesn't match. Try again.";
pub const NOT_COMPLETED: &str = "The sign-in did not complete.";
pub const SESSION_ENDED: &str = "Your hub session ended. Sign in again.";
pub const NO_WEB_SCOPE: &str = "This account may not use the browser version. Ask your hub admin.";
/// A sign-in the user gave up, or started again: no message.
pub const CANCELLED: &str = "cancelled";

/// Why a hub OAuth call failed. Its text never holds a secret.
#[derive(Clone, Debug, PartialEq)]
pub enum OAuthError {
    /// The metadata answer is missing, not JSON, or names another issuer (REQ-HSI-001.A3).
    NotAHub,
    /// `invalid_grant`: the code or refresh token is spent, expired or revoked.
    InvalidGrant,
    /// The hub could not be reached, or timed out.
    Network,
    /// Any other answer: its status and OAuth error code.
    Hub(String),
}

impl fmt::Display for OAuthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OAuthError::NotAHub => f.write_str(NOT_A_HUB),
            OAuthError::InvalidGrant => f.write_str("invalid_grant"),
            OAuthError::Network => f.write_str("hub not reachable"),
            OAuthError::Hub(e) => write!(f, "hub answered {e}"),
        }
    }
}

/// The endpoints of the hub's authorization server metadata (REQ-MOA-003).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Metadata {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    #[serde(default)]
    pub revocation_endpoint: Option<String>,
}

/// `<address>/.well-known/oauth-authorization-server`, checked to name `address` as its issuer (REQ-HSI-001).
pub async fn metadata(address: &str) -> Result<Metadata, OAuthError> {
    let address = address.trim_end_matches('/');
    let resp = CLIENT
        .get()
        .get(format!("{address}/.well-known/oauth-authorization-server"))
        .send()
        .await
        .map_err(|_| OAuthError::NotAHub)?;
    if !resp.status().is_success() {
        return Err(OAuthError::NotAHub);
    }
    let m: Metadata = resp.json().await.map_err(|_| OAuthError::NotAHub)?;
    if m.issuer.trim_end_matches('/') != address {
        return Err(OAuthError::NotAHub);
    }
    Ok(m)
}

/// The one-time values of a sign-in: `state`, the PKCE verifier and its S256 challenge.
pub struct Pkce {
    pub state: String,
    pub verifier: String,
    pub challenge: String,
}

impl fmt::Debug for Pkce {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Pkce { .. }")
    }
}

fn random() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("system random source");
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// A fresh state and verifier (RFC 7636 S256).
pub fn pkce() -> Pkce {
    let verifier = random();
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    Pkce { state: random(), verifier, challenge }
}

/// A random opaque value, for a session id that is not a hub token.
pub fn opaque_id() -> String {
    random()
}

/// The authorize URL the browser opens (REQ-HSI-001.A1, REQ-HSI-009.A1).
pub fn authorize_url(m: &Metadata, client_id: &str, redirect_uri: &str, scope: &str, p: &Pkce) -> String {
    let mut url = reqwest::Url::parse(&m.authorization_endpoint).unwrap_or_else(|_| reqwest::Url::parse("http://invalid/").unwrap());
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("scope", scope)
        .append_pair("state", &p.state)
        .append_pair("code_challenge", &p.challenge)
        .append_pair("code_challenge_method", "S256");
    url.into()
}

/// What the browser brought back to the redirect URI, checked against the sign-in's `state` (REQ-HSI-002).
pub fn code_of(query: &str, state: &str) -> Result<String, &'static str> {
    let mut got_state = None;
    let mut code = None;
    let mut error = None;
    for (k, v) in url_pairs(query) {
        match k.as_str() {
            "state" => got_state = Some(v),
            "code" => code = Some(v),
            "error" => error = Some(v),
            _ => {}
        }
    }
    if got_state.as_deref() != Some(state) {
        return Err(MISMATCH);
    }
    match (code, error.as_deref()) {
        (Some(c), None) if !c.is_empty() => Ok(c),
        (_, Some("access_denied")) => Err(CANCELLED),
        _ => Err(NOT_COMPLETED),
    }
}

fn url_pairs(query: &str) -> Vec<(String, String)> {
    reqwest::Url::parse(&format!("http://q/?{}", query.trim_start_matches('?')))
        .map(|u| u.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect())
        .unwrap_or_default()
}

fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// A session's tokens. `Debug` shows neither token.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Tokens {
    pub access: String,
    pub refresh: Option<String>,
    /// The access token's expiry, Unix seconds.
    pub expires_at: i64,
    /// The scopes the hub granted, space-separated (REQ-HSI-006).
    pub scope: String,
}

impl fmt::Debug for Tokens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tokens").field("expires_at", &self.expires_at).field("scope", &self.scope).finish_non_exhaustive()
    }
}

impl Tokens {
    pub fn scopes(&self) -> Vec<String> {
        self.scope.split_whitespace().map(str::to_string).collect()
    }
    pub fn has_scope(&self, s: &str) -> bool {
        self.scope.split_whitespace().any(|x| x == s)
    }
    fn due(&self) -> bool {
        self.expires_at - unix_now() <= REFRESH_AHEAD_SECS
    }
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
    #[serde(default)]
    scope: Option<String>,
}

#[derive(Deserialize)]
struct OAuthErrorBody {
    error: String,
}

async fn token_request(token_endpoint: &str, form: &[(&str, &str)], requested_scope: &str) -> Result<Tokens, OAuthError> {
    let resp = CLIENT.get().post(token_endpoint).form(form).send().await.map_err(|_| OAuthError::Network)?;
    let status = resp.status();
    let body = resp.bytes().await.map_err(|_| OAuthError::Network)?;
    if !status.is_success() {
        let code = serde_json::from_slice::<OAuthErrorBody>(&body).map(|e| e.error).unwrap_or_default();
        return Err(if code == "invalid_grant" { OAuthError::InvalidGrant } else { OAuthError::Hub(format!("{} {code}", status.as_u16())) });
    }
    let a: TokenAnswer = serde_json::from_slice(&body).map_err(|_| OAuthError::Hub(format!("{} unreadable", status.as_u16())))?;
    Ok(Tokens {
        access: a.access_token,
        refresh: a.refresh_token,
        expires_at: unix_now() + a.expires_in.unwrap_or(3600),
        // RFC 6749: an answer without `scope` granted what was asked.
        scope: a.scope.unwrap_or_else(|| requested_scope.to_string()),
    })
}

/// Redeems the code with the verifier and the same redirect URI (REQ-HSI-002.A1, REQ-MOA-006).
pub async fn redeem(m: &Metadata, client_id: &str, code: &str, verifier: &str, redirect_uri: &str) -> Result<Tokens, OAuthError> {
    token_request(
        &m.token_endpoint,
        &[("grant_type", "authorization_code"), ("code", code), ("code_verifier", verifier), ("client_id", client_id), ("redirect_uri", redirect_uri)],
        "rest:read",
    )
    .await
}

/// A new pair for the refresh token (REQ-ASI-007). The answer keeps the previous refresh token when it sends none.
pub async fn refresh(token_endpoint: &str, client_id: &str, t: &Tokens) -> Result<Tokens, OAuthError> {
    let Some(rt) = t.refresh.as_deref() else {
        return Err(OAuthError::InvalidGrant);
    };
    let mut n = token_request(token_endpoint, &[("grant_type", "refresh_token"), ("refresh_token", rt), ("client_id", client_id)], &t.scope).await?;
    if n.refresh.is_none() {
        n.refresh = t.refresh.clone();
    }
    Ok(n)
}

/// `POST <revocation endpoint>` with the refresh token, or the access token when there is none (REQ-ASI-010).
pub async fn revoke(revocation_endpoint: &str, client_id: &str, t: &Tokens) -> Result<(), OAuthError> {
    let (token, hint) = match &t.refresh {
        Some(r) => (r.as_str(), "refresh_token"),
        None => (t.access.as_str(), "access_token"),
    };
    let resp = CLIENT
        .get()
        .post(revocation_endpoint)
        .timeout(Duration::from_secs(5))
        .form(&[("token", token), ("token_type_hint", hint), ("client_id", client_id)])
        .send()
        .await
        .map_err(|_| OAuthError::Network)?;
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(OAuthError::Hub(resp.status().as_u16().to_string()))
    }
}

/// The signed-in account, from `GET <hub>/oauth/userinfo` (REQ-ASI-011).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UserInfo {
    #[serde(default)]
    pub sub: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default)]
    pub markets: Vec<String>,
}

pub async fn userinfo(address: &str, access: &str) -> Result<UserInfo, OAuthError> {
    let resp = CLIENT
        .get()
        .get(format!("{}/oauth/userinfo", address.trim_end_matches('/')))
        .bearer_auth(access)
        .send()
        .await
        .map_err(|_| OAuthError::Network)?;
    if !resp.status().is_success() {
        return Err(OAuthError::Hub(resp.status().as_u16().to_string()));
    }
    resp.json().await.map_err(|_| OAuthError::Hub("unreadable userinfo".into()))
}

/// Why a grant gave no access token.
#[derive(Clone, Debug, PartialEq)]
pub enum GrantError {
    /// The hub ended the session (`invalid_grant`): sign out locally (REQ-HSI-005.A4, REQ-HSI-007).
    Ended,
    /// The refresh failed for the network; the session is kept for the next call.
    Network,
}

/// A signed-in session's tokens at one hub, refreshed one at a time (REQ-HSI-005).
pub struct Grant {
    pub token_endpoint: String,
    pub revocation_endpoint: Option<String>,
    pub client_id: String,
    tokens: tokio::sync::Mutex<Tokens>,
    /// Told the new tokens after each refresh, while the refresh lock is held (to store them).
    on_refresh: Box<dyn Fn(&Tokens) + Send + Sync>,
}

impl Grant {
    pub fn new(m: &Metadata, client_id: &str, tokens: Tokens, on_refresh: Box<dyn Fn(&Tokens) + Send + Sync>) -> Self {
        Self::from_endpoints(m.token_endpoint.clone(), m.revocation_endpoint.clone(), client_id, tokens, on_refresh)
    }

    pub fn from_endpoints(
        token_endpoint: String,
        revocation_endpoint: Option<String>,
        client_id: &str,
        tokens: Tokens,
        on_refresh: Box<dyn Fn(&Tokens) + Send + Sync>,
    ) -> Self {
        Self { token_endpoint, revocation_endpoint, client_id: client_id.to_string(), tokens: tokio::sync::Mutex::new(tokens), on_refresh }
    }

    /// The tokens as they are now (to store or revoke them).
    pub async fn tokens(&self) -> Tokens {
        self.tokens.lock().await.clone()
    }

    /// An access token for the next call: refreshed first when within 5 minutes of its expiry (REQ-HSI-005.A1).
    /// Callers waiting while another refreshes get the token that refresh brought: one token request for all
    /// (REQ-HSI-005.A2). A refresh that fails for the network gives the current token back (the next call retries).
    pub async fn access(&self) -> Result<String, GrantError> {
        let mut t = self.tokens.lock().await;
        if !t.due() {
            return Ok(t.access.clone());
        }
        match self.refresh_locked(&mut t).await {
            Ok(()) => Ok(t.access.clone()),
            Err(GrantError::Network) => Ok(t.access.clone()),
            Err(e) => Err(e),
        }
    }

    /// After a hub `401` for `used`: a refresh, unless another call already replaced that token (REQ-HSI-005.A3).
    pub async fn refreshed_after(&self, used: &str) -> Result<String, GrantError> {
        let mut t = self.tokens.lock().await;
        if t.access != used {
            return Ok(t.access.clone());
        }
        self.refresh_locked(&mut t).await?;
        Ok(t.access.clone())
    }

    async fn refresh_locked(&self, t: &mut Tokens) -> Result<(), GrantError> {
        match refresh(&self.token_endpoint, &self.client_id, t).await {
            Ok(n) => {
                *t = n;
                (self.on_refresh)(t);
                Ok(())
            }
            Err(OAuthError::InvalidGrant) => Err(GrantError::Ended),
            Err(_) => Err(GrantError::Network),
        }
    }

    /// Ends the grant at the hub (REQ-HSI-007). Errors are the caller's to ignore: the local sign-out happens anyway.
    pub async fn revoke(&self) -> Result<(), OAuthError> {
        let Some(endpoint) = self.revocation_endpoint.as_deref() else {
            return Ok(());
        };
        let t = self.tokens().await;
        revoke(endpoint, &self.client_id, &t).await
    }

    /// Sends a hub request built with the session's access token; a `401` is retried once after a refresh, a
    /// second `401` goes back to the caller (REQ-HSI-005.A3). `Err(Ended)`: the hub ended the session.
    pub async fn send(&self, build: impl Fn(&str) -> RequestBuilder) -> Result<Result<Response, reqwest::Error>, GrantError> {
        let token = self.access().await?;
        let first = build(&token).send().await;
        match &first {
            Ok(r) if r.status() == StatusCode::UNAUTHORIZED => {}
            _ => return Ok(first),
        }
        let token = self.refreshed_after(&token).await?;
        Ok(build(&token).send().await)
    }
}

/// The scope names the hub may grant an app (REQ-ASI-004): for showing what was granted.
pub fn has_scope(scope: &str, s: &str) -> bool {
    scope.split_whitespace().any(|x| x == s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> Metadata {
        Metadata {
            issuer: "https://hub.example".into(),
            authorization_endpoint: "https://hub.example/oauth/authorize".into(),
            token_endpoint: "https://hub.example/oauth/token".into(),
            revocation_endpoint: Some("https://hub.example/oauth/revoke".into()),
        }
    }

    // specs/hub-sign-in.md REQ-HSI-001.A1, REQ-HSI-006.A1
    #[test]
    fn the_authorize_url_carries_the_pkce_values_and_scopes() {
        let p = pkce();
        let url = reqwest::Url::parse(&authorize_url(&meta(), DESKTOP_CLIENT, "http://127.0.0.1:5000/hub-auth", DESKTOP_SCOPES, &p)).unwrap();
        assert!(url.as_str().starts_with("https://hub.example/oauth/authorize?"));
        let q: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(q["client_id"], "opentrader-desktop");
        assert_eq!(q["response_type"], "code");
        assert_eq!(q["code_challenge_method"], "S256");
        assert_eq!(q["scope"], "rest:read sync:rw community:rw stream:rt");
        assert_eq!(q["redirect_uri"], "http://127.0.0.1:5000/hub-auth");
        assert_eq!(q["state"], p.state);
        assert_eq!(q["code_challenge"], base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(p.verifier.as_bytes())));
        assert!(!url.as_str().contains(&p.verifier), "the verifier never goes to the browser");
        let other = pkce();
        assert_ne!((other.state, other.verifier), (p.state, p.verifier));
    }

    // REQ-HSI-002.A2, A3
    #[test]
    fn the_answer_is_checked_against_the_state() {
        assert_eq!(code_of("code=c&state=s1", "s1"), Ok("c".into()));
        assert_eq!(code_of("code=c&state=other", "s1"), Err(MISMATCH));
        assert_eq!(code_of("code=c", "s1"), Err(MISMATCH));
        assert_eq!(code_of("error=access_denied&state=s1", "s1"), Err(CANCELLED));
        assert_eq!(code_of("error=server_error&state=s1", "s1"), Err(NOT_COMPLETED));
        assert_eq!(code_of("state=s1", "s1"), Err(NOT_COMPLETED));
    }

    // REQ-HSI-004.A4
    #[test]
    fn debug_texts_hold_no_secret() {
        let t = Tokens { access: "mdh_live_secret".into(), refresh: Some("mdh_refresh_secret".into()), expires_at: 1, scope: "rest:read".into() };
        let d = format!("{t:?} {:?} {}", pkce(), OAuthError::InvalidGrant);
        assert!(!d.contains("secret"), "{d}");
        assert!(t.has_scope("rest:read") && !t.has_scope("web"));
    }
}
