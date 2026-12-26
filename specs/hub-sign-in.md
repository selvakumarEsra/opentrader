---
id: HSI-DOC
title: Signing in to the owner's market data hub from the app
owner: "@selvakumar"
priority: high
version: 2
depends_on: [INHUB-DOC]
---

<!-- id: HSI-DOC -->
# Signing in to the owner's market data hub from the app

Today the app reaches the hub with a token pasted into Settings > Market data hub (REQ-FUND-VIEW-001, INHUB-DOC),
and its Community tab signs in to upstream's community server with Google, GitHub or Discord
(`src/data/community/session.ts`). The hub replaces both: the user signs in once with the hub account an admin
created, through the hub portal's OAuth 2.1 + PKCE sign-in in the system browser (market-data-hub
`specs/app-sign-in.md`, ASI-DOC). The tokens that sign-in returns are used for every hub call: Indian market data,
fundamentals, and later account sync, community and the real-time stream.

The user experience stays upstream's: a Sign in button opens the system browser, the browser comes back to the app on
a loopback address, a click while the browser is waiting starts over (upstream #174, `d86883cb`), and the session
follows across the app's windows. What changes is the server (the hub origin of Settings, not
`community.opentrader.markets`), the single account type (no provider choice), and that the session is an access
token refreshed silently instead of a long-lived session token.

The browser version (`--mode web`, served by the fork's web server on a subdomain of the hub origin, such as
`app.<hub host>`) works differently (owner decision, 26/12/2026): its server session is the only sign-in. The web
server signs in to the hub, keeps the user's tokens on the server, and attaches the user's token to the hub calls the
page makes through it. The page never holds a hub token (REQ-HSI-004, REQ-HSI-009).

Non-goals: e-mail one-time codes and outside providers (owner decision 26/12/2026); creating or deleting the hub
account from the app (an admin does it, REQ-PRT-001); the community, sync and stream features themselves; the web
server's other rules (WEB-DOC, WEBB-DOC), beyond the sign-in of REQ-HSI-009.

Test plan: Rust unit tests for the loopback listener, the token store and the refresh single-flight against a stub
hub; vitest for the session state machine (sign-in, restart on second click, cancel, refresh, sign-out), with the
sign-in test waiting for the browser to be opened rather than checking once (upstream #325, `a1effdf5`); one
end-to-end run against a hub in `pgtest`.

<!-- id: REQ-HSI-001 -->
## Sign-in MUST go to the hub origin set in Settings

The hub origin is the address of Settings > Market data hub (`settings.hubAddress`, REQ-FUND-VIEW-001): `https`, or
`http` on this computer. Sign in reads the hub's authorization server metadata
(`<hub>/.well-known/oauth-authorization-server`, REQ-MOA-003) and uses the endpoints it names. Without a valid
address there is no Sign in button, only the message to set the address first. Changing the address signs the app
out of the previous hub (REQ-HSI-007) before anything is sent to the new one.

implementations:
  - src-tauri/crates/core/src/hub_oauth.rs:metadata
  - src-tauri/crates/core/src/hub_oauth.rs:authorize_url
  - src-tauri/src/hub_session.rs:Hub.sign_in
  - src-tauri/src/hub_session.rs:Hub.address_changed
  - src-tauri/src/hub_market.rs:hub_use_market
  - src/data/hub/session.ts:hubAccountView

verifies:
  - src-tauri/crates/core/src/hub_oauth.rs:the_authorize_url_carries_the_pkce_values_and_scopes
  - src-tauri/src/hub_session.rs:signs_in_through_the_loopback_address
  - src-tauri/src/hub_session.rs:an_address_that_is_not_a_hub_opens_no_browser
  - src-tauri/src/hub_session.rs:sign_out_revokes_and_forgets
  - src/data/hub/__tests__/session.test.ts:asks for the address first

**Acceptance**
<!-- id: REQ-HSI-001.A1 -->
- With the address `https://hub.example`, Sign in opens a browser URL under `https://hub.example/oauth/authorize` with `client_id=opentrader-desktop`, `response_type=code`, `code_challenge_method=S256`, a `code_challenge`, a `state` and a loopback `redirect_uri`.
<!-- id: REQ-HSI-001.A2 -->
- With no address, or one refused by REQ-FUND-VIEW-001.A3, no browser is opened and Settings says the hub address is needed.
<!-- id: REQ-HSI-001.A3 -->
- An address whose metadata answer is missing, not JSON, or has an `issuer` different from the address shows "This address is not a market data hub" and opens no browser.
<!-- id: REQ-HSI-001.A4 -->
- Changing the address while signed in revokes and forgets the old session first; no token of the old hub is ever sent to the new address.

<!-- id: REQ-HSI-002 -->
## The desktop app MUST receive the browser's answer on a loopback address

The app opens a listener on `127.0.0.1` on a port the system picks, sends
`redirect_uri=http://127.0.0.1:<port>/hub-auth` (REQ-ASI-002) and opens the authorize URL in the system browser. The
first request to `/hub-auth` ends the wait: the browser gets a short page saying the sign-in finished (or did not)
and that the tab can be closed. Other requests (the tab icon) get `404` and the wait continues. A wait left
unanswered ends after 10 minutes. The app then checks `state`, and redeems the `code` with the PKCE verifier and the
same `redirect_uri` (REQ-MOA-006).

implementations:
  - src-tauri/src/hub_session.rs:wait
  - src-tauri/src/hub_session.rs:page
  - src-tauri/crates/core/src/hub_oauth.rs:code_of
  - src-tauri/crates/core/src/hub_oauth.rs:redeem

verifies:
  - src-tauri/src/hub_session.rs:signs_in_through_the_loopback_address
  - src-tauri/src/hub_session.rs:a_wrong_or_refused_answer_redeems_nothing
  - src-tauri/crates/core/src/hub_oauth.rs:the_answer_is_checked_against_the_state

**Acceptance**
<!-- id: REQ-HSI-002.A1 -->
- A browser request to `http://127.0.0.1:<port>/hub-auth?code=c&state=<same>` makes the app call the token endpoint with `code=c`, the verifier, `client_id=opentrader-desktop` and the same `redirect_uri`; the browser page contains neither the code nor any token.
<!-- id: REQ-HSI-002.A2 -->
- An answer with a different `state` is refused with "The sign-in answer doesn't match. Try again." and no token request is made.
<!-- id: REQ-HSI-002.A3 -->
- An answer with `error=access_denied` ends the sign-in as cancelled, with no error shown; any other `error` shows "The sign-in did not complete."
<!-- id: REQ-HSI-002.A4 -->
- The listener accepts connections only on `127.0.0.1`, and after the answer, a cancel or the 10-minute timeout the port is closed.

<!-- id: REQ-HSI-003 -->
## A click while the browser sign-in waits MUST start it over

As upstream #174: when the browser tab was closed or lost, a new click on Sign in ends the waiting sign-in and starts
a fresh one, with a new port, `state` and verifier, and opens the browser again. Cancel ends a waiting sign-in at
once. An answer that arrives for an ended sign-in is never redeemed.

implementations:
  - src-tauri/src/hub_session.rs:Hub.begin
  - src-tauri/src/hub_session.rs:Hub.cancel
  - src-tauri/src/hub_session.rs:hub_sign_in_cancel
  - src/data/hub/session.ts:hubSignIn
  - src/data/hub/session.ts:cancelHubSignIn

verifies:
  - src-tauri/src/hub_session.rs:a_second_click_starts_over_and_cancel_ends_at_once
  - src/data/hub/__tests__/session.test.ts:a second click starts the sign-in over and keeps the button busy until it ends
  - src/data/hub/__tests__/session.test.ts:cancel frees the button at once

**Acceptance**
<!-- id: REQ-HSI-003.A1 -->
- Clicking Sign in twice opens the browser twice; the first sign-in rejects as cancelled, its port is closed, and the button is busy until the second one ends.
<!-- id: REQ-HSI-003.A2 -->
- Completing the second sign-in in the browser signs the app in; a code that reached the app for the first sign-in is not sent to the token endpoint.
<!-- id: REQ-HSI-003.A3 -->
- Cancel while waiting frees the button at once and closes the port; no browser page is opened.

<!-- id: REQ-HSI-004 -->
## The session's tokens MUST be kept only in the system's credential store, or on the web server for the browser version

The access token, the refresh token and the access token's expiry are stored in the OS keychain (credential store)
under the app's identifier, as the pasted hub token already is (REQ-FUND-VIEW-001). They are never written to the
settings file, `kv`, the app log, error messages or the browser's address bar. Where the credential store is not
available the session lasts until the app closes, and Settings says so. In the browser version the page holds no hub
token at all, in memory or in storage: the fork's web server keeps the tokens on the server, tied to the browser by
an opaque session cookie (`HttpOnly`, `Secure`, `SameSite=Lax`) that is not a hub token (REQ-HSI-009).

implementations:
  - src-tauri/src/hub_session.rs:Keychain
  - src-tauri/src/hub_session.rs:Hub.save
  - src-tauri/src/hub_session.rs:Hub.restore
  - src-tauri/crates/core/src/hub_oauth.rs:Tokens
  - src-tauri/crates/server/src/hub_auth.rs:callback
  - src-tauri/crates/server/src/hub_auth.rs:session_cookie
  - src/data/hub/session.ts:hubAuthHeader

verifies:
  - src-tauri/src/hub_session.rs:signs_in_through_the_loopback_address
  - src-tauri/src/hub_session.rs:without_a_credential_store_the_session_lasts_until_the_app_closes
  - src-tauri/src/hub_session.rs:the_view_and_events_hold_no_token
  - src-tauri/crates/core/src/hub_oauth.rs:debug_texts_hold_no_secret
  - src-tauri/crates/server/src/hub_auth.rs:signs_in_through_the_web_server
  - src/data/hub/__tests__/session.test.ts:has no header and calls /hub on its own origin
  - src/data/hub/__tests__/session.test.ts:says when the session lasts only until the app closes, and why it ended

**Acceptance**
<!-- id: REQ-HSI-004.A1 -->
- After sign-in and an app restart the session is restored, and neither token's text is found in the settings file, the `kv` store or the app log.
<!-- id: REQ-HSI-004.A2 -->
- With the credential store failing, sign-in still succeeds, Settings shows "Signed in until the app closes", and after a restart the app is signed out.
<!-- id: REQ-HSI-004.A3 -->
- In the browser version, no hub access or refresh token is found in `localStorage`, `sessionStorage`, IndexedDB, a cookie, or any answer the web server sends to the page, after sign-in or after a refresh; the session cookie is `HttpOnly` and its value is not a hub token.
<!-- id: REQ-HSI-004.A4 -->
- No log line, error message or usage event made during sign-in, refresh or sign-out contains the code, the verifier, or either token.

<!-- id: REQ-HSI-005 -->
## The access token MUST be refreshed without the user noticing

Before a hub call, an access token within 5 minutes of its expiry is refreshed with the refresh token
(REQ-ASI-007). A hub answer `401` `token_expired` triggers one refresh and one retry of the call. Only one refresh runs
at a time for the whole app, across all its windows, because the hub revokes the grant when a replaced refresh token
is presented again (REQ-MOA-006.A5). A refresh answered `invalid_grant` signs the app out locally (REQ-HSI-007) and
shows "Your hub session ended. Sign in again."; a refresh that fails for the network keeps the session and retries on
the next call.

implementations:
  - src-tauri/crates/core/src/hub_oauth.rs:Grant.access
  - src-tauri/crates/core/src/hub_oauth.rs:Grant.refreshed_after
  - src-tauri/crates/core/src/hub_oauth.rs:Grant.send
  - src-tauri/src/hub_session.rs:Hub.send
  - src-tauri/src/hub_session.rs:Hub.ended
  - src/data/hub/session.ts:hubFetch

verifies:
  - src-tauri/src/hub_session.rs:a_token_near_its_expiry_is_refreshed_before_the_call
  - src-tauri/src/hub_session.rs:one_refresh_for_many_calls
  - src-tauri/src/hub_session.rs:a_401_is_retried_once_after_a_refresh
  - src-tauri/src/hub_session.rs:an_ended_grant_signs_out_and_a_timeout_keeps_the_session
  - src-tauri/crates/server/src/hub_auth.rs:other_routes_attach_the_visitors_token
  - src/data/hub/__tests__/session.test.ts:retries a 401 once with the refreshed header, and never with another token

**Acceptance**
<!-- id: REQ-HSI-005.A1 -->
- With an access token 4 minutes from expiry, the next Market API call first refreshes, then calls with the new token; the new tokens are stored.
<!-- id: REQ-HSI-005.A2 -->
- Ten hub calls from three windows at the moment of expiry cause exactly one token request to the hub, and all ten calls use the new access token.
<!-- id: REQ-HSI-005.A3 -->
- A call answered `401` `token_expired` is retried once after a refresh; a second `401` is reported to the caller and no third request is made.
<!-- id: REQ-HSI-005.A4 -->
- A refresh answered `invalid_grant` leaves the app signed out with the message above; a refresh that times out leaves it signed in.

<!-- id: REQ-HSI-006 -->
## The app MUST request its scopes and show what the hub granted

The desktop app asks for `rest:read sync:rw community:rw stream:rt` (REQ-ASI-004); the browser version's web server
asks for the same plus `web` (REQ-HSI-009). The hub grants only what the admin allows: by default `rest:read`,
`sync:rw` and `community:rw`, while `stream:rt` and `web` stay off until an admin enables them for the user. So the
app reads the token answer's `scope` and the account from `GET <hub>/oauth/userinfo` (REQ-ASI-011). Settings shows
the signed-in e-mail and name and which of market data, sync, community and real-time were granted; a feature whose
scope is missing says to ask the hub admin and makes no call that needs it. Without `stream:rt` the app opens no
stream and polls the hub's snapshots (INHUB-DOC).

implementations:
  - src-tauri/crates/core/src/hub_oauth.rs:DESKTOP_SCOPES
  - src-tauri/crates/core/src/hub_oauth.rs:userinfo
  - src-tauri/src/hub_session.rs:Hub.view
  - src-tauri/src/hub_session.rs:has_scope
  - src/data/hub/session.ts:hasScope
  - src/window/header/app-settings/HubTab.tsx:HubAccount
  - src-tauri/src/hub_live.rs:config_of
  - src-tauri/crates/server/src/hub_stream.rs:stream

verifies:
  - src-tauri/crates/core/src/hub_oauth.rs:the_authorize_url_carries_the_pkce_values_and_scopes
  - src-tauri/src/hub_session.rs:signs_in_through_the_loopback_address
  - src/data/hub/__tests__/session.test.ts:shows the account and which features were granted
  - src/data/hub/__tests__/session.test.ts:follows the session across windows and tells what changed
  - src-tauri/src/hub_live.rs:the_stream_follows_the_session_scopes
  - src-tauri/crates/core/src/data/market_stream/hub.rs:without_stream_rt_no_stream_opens_and_snapshots_are_polled
  - src-tauri/crates/core/src/data/market_stream/hub.rs:a_stream_rt_token_opens_the_real_time_route_with_the_auth_message_first
  - src-tauri/crates/server/src/hub_auth.rs:without_stream_rt_the_server_opens_no_stream

**Acceptance**
<!-- id: REQ-HSI-006.A1 -->
- The desktop authorize URL's `scope` is exactly `rest:read sync:rw community:rw stream:rt`.
<!-- id: REQ-HSI-006.A2 -->
- With a granted `scope` of `rest:read sync:rw`, Settings shows the user's e-mail, market data and sync as granted, and community and real-time as "ask your hub admin".
<!-- id: REQ-HSI-006.A3 -->
- Without `stream:rt`, the app opens no real-time stream to the hub and polls snapshots; with it, it opens `/market/v1/stream/rt`.

<!-- id: REQ-HSI-007 -->
## Sign-out MUST revoke the session at the hub and forget it here

Sign out sends the refresh token to the hub's revocation endpoint (REQ-ASI-010), then removes both tokens from the
credential store and tells the app's other windows, which show signed out too. The local sign-out happens even when
the hub cannot be reached. A hub answer `401` `token_revoked` or `user_disabled` that a refresh cannot repair also
signs out locally.

implementations:
  - src-tauri/src/hub_session.rs:Hub.sign_out
  - src-tauri/src/hub_session.rs:Hub.forget
  - src-tauri/crates/core/src/hub_oauth.rs:revoke
  - src-tauri/src/hub_session.rs:HubSessionChanged
  - src/data/hub/session.ts:hubSignOut

verifies:
  - src-tauri/src/hub_session.rs:sign_out_revokes_and_forgets
  - src-tauri/src/hub_session.rs:an_ended_grant_signs_out_and_a_timeout_keeps_the_session
  - src/data/hub/__tests__/session.test.ts:follows the session across windows and tells what changed

**Acceptance**
<!-- id: REQ-HSI-007.A1 -->
- Sign out calls `POST <hub>/oauth/revoke` with the refresh token and `client_id`; afterwards the credential store holds no hub session and every window shows signed out.
<!-- id: REQ-HSI-007.A2 -->
- With the hub unreachable, Sign out still leaves the app signed out within 5 seconds, and no later hub call carries the old access token.
<!-- id: REQ-HSI-007.A3 -->
- After an admin revokes the connection in the portal, the app's next hub call ends signed out with "Your hub session ended. Sign in again."

<!-- id: REQ-HSI-008 -->
## Hub calls MUST use the signed-in session before a pasted token

While signed in, every hub call (INHUB-DOC market data, REQ-FUND-VIEW-002 fundamentals, and later sync, community and
stream) carries the session's access token, which replaces the token pasted in Settings. The pasted token is used only
while signed out, so a user without sign-in keeps working as today (owner decision, 26/12/2026). Signing in or out
takes effect for the next call without a restart, as saving a token does (REQ-INHUB-001). The browser version has no
pasted token: its page holds no hub token (REQ-HSI-004), so its hub calls work only through the web server's
session.

implementations:
  - src-tauri/src/hub_session.rs:Hub.bearer
  - src-tauri/src/hub_session.rs:send
  - src-tauri/src/hub_session.rs:hub_auth_header
  - src-tauri/src/hub.rs:hub_test
  - src-tauri/src/hub.rs:get_text
  - src-tauri/src/hub_market.rs:route
  - src/data/hub/session.ts:hubAuthHeader

verifies:
  - src-tauri/src/hub_session.rs:the_session_comes_before_the_pasted_token
  - src-tauri/src/hub_session.rs:a_401_is_retried_once_after_a_refresh
  - src-tauri/src/hub_session.rs:an_ended_grant_signs_out_and_a_timeout_keeps_the_session
  - src/data/hub/__tests__/session.test.ts:asks Rust for the header of the hub address

**Acceptance**
<!-- id: REQ-HSI-008.A1 -->
- Signed in with a pasted token also saved, a request for `NSE:RELIANCE` bars carries the session's access token, not the pasted one.
<!-- id: REQ-HSI-008.A2 -->
- After sign-out, the next `NSE:RELIANCE` request carries the pasted token; with no pasted token it is not routed to the hub (REQ-INHUB-001.A2).
<!-- id: REQ-HSI-008.A3 -->
- Settings' Test (REQ-FUND-VIEW-001) reports "Connected" for a valid session with no pasted token.
<!-- id: REQ-HSI-008.A4 -->
- While signed in, no hub request carries the pasted token, also when the session's call is answered 401 and the refresh fails; the app signs out (REQ-HSI-007) instead of falling back to it within the same call.

<!-- id: REQ-HSI-009 -->
## The browser version MUST sign in through its own web server, which keeps the session and calls the hub for the page

The browser version (`--mode web`) is served by the fork's web server on a subdomain of the hub origin (such as
`app.<hub host>`). Its server session is the only sign-in (owner decision, 26/12/2026). Sign in navigates the page to
the web server's `/hub-auth/start`. The web server makes the `state` and PKCE verifier, and redirects the browser to
the hub's authorize URL with `client_id=opentrader-web`, the scopes of REQ-HSI-006 plus `web`, and the
`redirect_uri` `<its origin>/auth/callback` that the hub operator registered (REQ-ASI-003; the hub's deploy
registers `/auth/callback`, so the web server answers there, and at `/hub-auth/callback` too). On the callback the
web server checks `state`, redeems the code, and keeps the tokens on the server under a new session. It then sets
the session cookie (REQ-HSI-004) and redirects to the app. A grant without the admin-granted `web` scope is revoked
at once and the page shows "This account may not use the browser version. Ask your hub admin."

The page calls the hub only through the web server (its `/hub/` paths), which attaches the session's access token,
refreshes it on the server with one refresh at a time per session (REQ-HSI-005), and never returns a token to the
page. A second Sign in click starts a fresh `state` and verifier; a callback carrying an older `state` is refused, as
in REQ-HSI-003. Sign out asks the web server to revoke the refresh token at the hub (REQ-HSI-007) and to delete the
server session, and the cookie is cleared. Synced data stored in the browser is removed after the user confirms
(REQ-ASYNC-011).

implementations:
  - src-tauri/crates/server/src/hub_auth.rs:start
  - src-tauri/crates/server/src/hub_auth.rs:callback
  - src-tauri/crates/server/src/hub_auth.rs:sign_out
  - src-tauri/crates/server/src/hub_auth.rs:proxy
  - src-tauri/crates/server/src/hub_auth.rs:HubAuth.send
  - src-tauri/crates/server/src/main.rs:main

verifies:
  - src-tauri/crates/server/src/hub_auth.rs:signs_in_through_the_web_server
  - src-tauri/crates/server/src/hub_auth.rs:the_page_reaches_the_hub_through_the_server
  - src-tauri/crates/server/src/hub_auth.rs:a_state_not_issued_or_used_is_refused
  - src-tauri/crates/server/src/hub_auth.rs:a_grant_without_web_is_revoked
  - src-tauri/crates/server/src/hub_auth.rs:sign_out_revokes_and_the_cookie_no_longer_works

**Acceptance**
<!-- id: REQ-HSI-009.A1 -->
- In the browser version, Sign in leads the browser to the hub's authorize URL with `client_id=opentrader-web`, a `scope` holding `web`, and `redirect_uri` `<origin>/auth/callback`; no pop-up window is opened.
<!-- id: REQ-HSI-009.A2 -->
- After sign-in, a page request for `NSE:RELIANCE` bars goes to the web server's origin with no `Authorization` header, and the web server's request to the hub carries the session's access token.
<!-- id: REQ-HSI-009.A3 -->
- A callback with a `state` the web server did not issue, or an already-used one, is refused with "The sign-in answer doesn't match. Try again.", no token request is made, and no session cookie is set.
<!-- id: REQ-HSI-009.A4 -->
- A user whose grant lacks `web` gets the message above, the grant is revoked at the hub, and no session is created.
<!-- id: REQ-HSI-009.A5 -->
- A page request to the web server's `/hub/` paths without a valid session cookie answers 401 and sends nothing to the hub.
<!-- id: REQ-HSI-009.A6 -->
- After Sign out, the old session cookie no longer reaches the hub through the web server, and the hub reports the refresh token revoked.

<!-- id: REQ-HSI-010 -->
## Release builds MUST NOT reach upstream's community server

`VITE_COMMUNITY_URL` (`src/data/community/api.ts`) is set to `<hub>/community`, where the hub serves its community
(owner decision, 26/12/2026), not to the hub origin's root. Until the hub's community (HUB-6) is live, releases are
built with `VITE_COMMUNITY_ENABLED=0`, which hides the Community tab, its menus and the strategy report's share
button. A release build that has the community enabled must have `VITE_COMMUNITY_URL` set; the default
`https://community.opentrader.markets` is never used by a release, nor is any other upstream server (REQ-UPS-015).
Hub sign-in (Settings > Market data hub) does not depend on `VITE_COMMUNITY_ENABLED`.

implementations:
  - scripts/check-community-env.mjs:communityEnvProblem
  - .github/workflows/release.yml
  - .github/workflows/web-image.yml
  - src/window/header/app-settings/HubTab.tsx:HubAccount

verifies:
  - src/data/hub/__tests__/community-release-env.test.ts:passes with community off
  - src/data/hub/__tests__/community-release-env.test.ts:fails with community on and the address unset, upstream's, or not <hub>/community
  - src/data/hub/__tests__/community-release-env.test.ts:is run by the desktop and the web release workflows before the frontend is built
  - src/data/hub/__tests__/community-release-env.test.ts:hides the Community tab and sends no community request
  - src/data/hub/__tests__/session.test.ts:offers Sign in whatever VITE_COMMUNITY_ENABLED is

**Acceptance**
<!-- id: REQ-HSI-010.A1 -->
- A release build made with `VITE_COMMUNITY_ENABLED=0` shows no Community tab, and no request from it goes to `community.opentrader.markets`.
<!-- id: REQ-HSI-010.A2 -->
- The release workflow fails when `VITE_COMMUNITY_ENABLED` is not `0` and `VITE_COMMUNITY_URL` is unset, contains `opentrader.markets`, or does not end in `/community`.
<!-- id: REQ-HSI-010.A3 -->
- With `VITE_COMMUNITY_ENABLED=0`, Settings > Market data hub still offers Sign in and the signed-in session is used for Indian market data.
