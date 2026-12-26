---
id: USEC-DOC
title: Opt-in usage statistics sent to the owner's market data hub
owner: "@selvakumar"
priority: low
version: 2
depends_on: [HSI-DOC]
---

<!-- id: USEC-DOC -->
# Opt-in usage statistics sent to the owner's market data hub

The app's usage statistics (`src/data/analytics.ts`, with `screener-telemetry.ts`, `error-reports.ts` and
`assistant/telemetry.ts`) come from upstream: on by default, sent to a third-party analytics service through
upstream's relay (`https://demo.opentrader.markets/ingest`) when the build has `VITE_POSTHOG_KEY`, with a random
install id. Upstream's 58156654 (`src/data/paid/offer-stats.ts`) and 78e5e69e (`src/data/screen-telemetry.ts`) add
events for the live data offer and for Script Lab, the Scalping Desk and Themes. In the fork these events go to the
owner's hub instead (market-data-hub `specs/app-usage-events.md`, USE-DOC): only after the user switches them on,
only while signed in to the hub (HSI-DOC), and only the hub's catalogued events.

Scope: the Settings switch, when events are sent and where, what an event may carry, batching, and how a failed send
behaves. The existing `track(...)` calls stay where they are; this document changes where they go and what passes.

Non-goals: error reports and AI-assistant conversations (they carry free text and are never sent), events while
signed out, and events from charts embedded in other sites. The browser version sends events too, when its user
opted in (owner's decision, 26/12/2026), but never from the page: its web server sends them with the user's token
(REQ-USEC-002, WEBB-DOC REQ-WEBB-020).

Test plan: vitest for the switch, the catalogue filter, batching and send failures against a stub hub; a Rust test of
the desktop backend's send and of the web server's relay with the user's token (evidence: unit, contract).

<!-- id: REQ-USEC-001 -->
## Usage statistics MUST be off until the user switches them on

Settings > Service > Privacy shows "Send usage statistics to the hub", off on a new install and on every install that
never switched it on in the fork. A choice made under upstream's default-on switch does not carry over. The switch
links to the privacy page of the hub's public site (REQ-SITE-012). Switching it off drops every event waiting to be
sent.

implementations:
  - src/data/analytics.ts:setAnalyticsEnabled
  - src/data/analytics.ts:privacyUrl
  - src/window/header/app-settings/ServiceTab.tsx:ServiceTab

verifies:
  - src/data/__tests__/analytics.test.ts:A1 off on a new install and on one whose upstream switch says on; nothing queued
  - src/data/__tests__/analytics.test.ts:A2 on queues beta_screen_shown; off empties the queue and queues nothing more
  - src/data/__tests__/analytics.test.ts:A3 the choice is kept in the app's store and read at the next start
  - src/data/__tests__/analytics.test.ts:A4 the privacy link is the hub's /opentrader/privacy, never opentrader.markets

**Acceptance**
<!-- id: REQ-USEC-001.A1 -->
- On a new install, and on an install whose stored upstream switch says on, the fork's switch reads off and no event is queued.
<!-- id: REQ-USEC-001.A2 -->
- After switching on, a `beta_screen_shown` for `themes` is queued; after switching off, the queue is empty and nothing more is queued.
<!-- id: REQ-USEC-001.A3 -->
- The choice survives an app restart and an app update.
<!-- id: REQ-USEC-001.A4 -->
- The privacy link opens `<hub origin>/opentrader/privacy` of the hub set in Settings, never `opentrader.markets`.

<!-- id: REQ-USEC-002 -->
## Events MUST be sent only to the hub, and only while signed in to it

Events go to `POST <hub origin>/v1/app-events` with the signed-in session's access token (HSI-DOC, REQ-HSI-008);
a pasted hub token is never used for them. While signed out nothing is queued; signing out drops the queue. On the
desktop the request leaves from the app backend, through the proxy of Settings > Network when one is set. In the
browser version the page holds no hub token: it hands each batch to its web server's `/api`, and the server sends it
to the hub with the signed-in user's own access token from the server session (REQ-WEBB-020), never with the server's
shared hub token.

implementations:
  - src/data/analytics.ts:track
  - src/data/analytics.ts:initAnalytics
  - src-tauri/src/app_events.rs:hub_app_events

verifies:
  - src/data/__tests__/analytics.test.ts:A1 signed out, nothing is queued or sent
  - src/data/__tests__/analytics.test.ts:A2 a flushed batch is one request to the hub through the backend (session token there)
  - src/data/__tests__/analytics.test.ts:A3 signing out with 5 queued leaves the queue empty; they are not sent after a later sign-in
  - src/data/__tests__/analytics.test.ts:A4 browser version: the batch goes to the web server's /hub relay, not the hub's origin
  - src-tauri/src/hub_session.rs:usage_events_go_with_the_session_token_only

**Acceptance**
<!-- id: REQ-USEC-002.A1 -->
- With the switch on and the user signed out, opening Themes queues nothing and makes no request.
<!-- id: REQ-USEC-002.A2 -->
- Signed in with the switch on, a flushed batch is one `POST <hub origin>/v1/app-events` carrying `Authorization: Bearer <session access token>`; with only a pasted token saved, no request is made.
<!-- id: REQ-USEC-002.A3 -->
- Signing out with 5 events queued leaves the queue empty; they are not sent after a later sign-in.
<!-- id: REQ-USEC-002.A4 -->
- In the browser version with the switch on, a flushed batch makes no request from the page to the hub's origin; the hub receives it from the web server with that user's access token. With the switch off, the server sends nothing for that user.

<!-- id: REQ-USEC-003 -->
## The app MUST NOT send usage statistics to upstream or to any third party

Whatever the build's `VITE_POSTHOG_KEY`, no event, error report or assistant conversation goes to upstream's relay or
to an analytics service. Error reports stay in the window for Copy diagnostic info only.

implementations:
  - src/data/analytics.ts:checkEvent
  - src/data/assistant/telemetry.ts

verifies:
  - src/data/__tests__/analytics.test.ts:A1 the module names no upstream or analytics host
  - src/data/__tests__/analytics.test.ts:A2 error reports and the assistant's events are never queued

**Acceptance**
<!-- id: REQ-USEC-003.A1 -->
- A release build made with `VITE_POSTHOG_KEY` set, with the switch on and signed in, makes no request to `opentrader.markets`, `posthog.com` or any host other than the hub for statistics.
<!-- id: REQ-USEC-003.A2 -->
- An uncaught error and an assistant conversation produce no usage request; the error still appears in Copy diagnostic info.

<!-- id: REQ-USEC-004 -->
## Events MUST carry no symbol, price, script or free text

Only events of the hub's catalogue (REQ-USE-003) leave the app, each with only the catalogued property keys and
allowed values. The app drops anything else before queueing, so a symbol, price, quantity, script text, screen or
watchlist name, group name or typed text never leaves it. Each event carries `event`, `timestamp` (ISO UTC) and
`properties`; each batch carries `app_version` and `os`. No install id, IP consent flag or screen size is sent.

implementations:
  - src/data/analytics.ts:checkEvent
  - src/data/analytics.ts:batchBody
  - src/data/usage-catalogue.v1.json

verifies:
  - src/data/__tests__/analytics.test.ts:A1 an event with a ticker queues nothing
  - src/data/__tests__/analytics.test.ts:A2 an event out of the catalogue queues nothing
  - src/data/__tests__/analytics.test.ts:A3 a batch has app_version, os and events; each event event, timestamp and properties
  - src/data/__tests__/analytics.test.ts:A4 a repeated beta_screen_action once per 30 s; beta_screen_shown once per run and screen
  - src/data/__tests__/analytics.test.ts:A5 screener_changed with a field outside the screener catalogue is rejected
  - src/data/__tests__/usage-catalogue.test.ts:is the hub's file, when the hub checkout is next to this one
  - src/data/__tests__/usage-catalogue.test.ts:names every screener field and column set the app's screener_changed events can carry

**Acceptance**
<!-- id: REQ-USEC-004.A1 -->
- `track("beta_screen_action", {screen:"themes", action:"company_opened", ticker:"NSE:RELIANCE"})` queues nothing.
<!-- id: REQ-USEC-004.A2 -->
- `track("layout_saved", {...})`, not in the catalogue, queues nothing.
<!-- id: REQ-USEC-004.A3 -->
- A sent batch's JSON has only the keys `app_version`, `os` and `events`, and each event only `event`, `timestamp` and `properties`.
<!-- id: REQ-USEC-004.A4 -->
- A repeated `beta_screen_action` with the same screen, action and detail is queued at most once per 30 seconds; `beta_screen_shown` at most once per run and screen.
<!-- id: REQ-USEC-004.A5 -->
- A `screener_changed` with an allowed `change` word and `field` = `RELIANCE`, which is not in the screener field catalogue, is rejected before queueing: nothing is queued and no request is made.

<!-- id: REQ-USEC-005 -->
## Events MUST be sent in batches

The queue is sent 30 seconds after its first event, when it reaches 50 events, and once more when the window is
hidden or the app closes. It holds at most 200 events; past that the oldest goes. A batch holds at most 100 events
(REQ-USE-004).

implementations:
  - src/data/analytics.ts:track
  - src/data/analytics.ts:flush

verifies:
  - src/data/__tests__/analytics.test.ts:A1 ten events within 30 s are one request
  - src/data/__tests__/analytics.test.ts:A2 the 51st event within 30 s makes at most two requests in all
  - src/data/__tests__/analytics.test.ts:A3 with the hub unreachable the queue holds at most 200, the 201st replacing the oldest

**Acceptance**
<!-- id: REQ-USEC-005.A1 -->
- Ten events within 30 seconds are sent as one request, not ten.
<!-- id: REQ-USEC-005.A2 -->
- The 51st event within 30 seconds triggers no more than two requests in total.
<!-- id: REQ-USEC-005.A3 -->
- With the hub unreachable, the queue never holds more than 200 events, and the 201st replaces the oldest.

<!-- id: REQ-USEC-006 -->
## Sending MUST never block or interrupt the user

A send runs in the background and its result is never shown. A failed send is not retried more than once; the hub's
`429` defers the next send by its `Retry-After`; a `401` or `403` drops the batch and leaves the user signed in or
out as HSI-DOC decides.

implementations:
  - src/data/analytics.ts:flush
  - src-tauri/src/app_events.rs:hub_app_events

verifies:
  - src/data/__tests__/analytics.test.ts:A1 a hub taking 30 s to answer does not hold the app
  - src/data/__tests__/analytics.test.ts:A2 a 500 or no answer is retried once at most, silently
  - src/data/__tests__/analytics.test.ts:A3 a 429 with Retry-After 120 makes no request for 120 s
  - src/data/__tests__/analytics.test.ts:A4 a 403 app_token_required drops the batch and stops until the next sign-in
  - src-tauri/src/hub_session.rs:usage_events_go_with_the_session_token_only

**Acceptance**
<!-- id: REQ-USEC-006.A1 -->
- With the hub taking 30 seconds to answer, opening a tab, switching screens and typing in Script Lab respond as with statistics off (no frame over 50 ms caused by the send).
<!-- id: REQ-USEC-006.A2 -->
- A `500`, a timeout or an offline computer shows no dialog, toast or log error to the user, and the batch is retried at most once.
<!-- id: REQ-USEC-006.A3 -->
- A `429` with `Retry-After: 120` makes no further statistics request for 120 seconds.
<!-- id: REQ-USEC-006.A4 -->
- A `403` `app_token_required` drops the batch and makes no further statistics request until the next sign-in.
