---
id: HLS-DOC
title: Live data for Indian symbols from the hub's stream
owner: "@selvakumar"
priority: high
version: 2
depends_on: [INHUB-DOC, HSI-DOC]
---

<!-- id: HLS-DOC -->
# Live data for Indian symbols from the hub's stream

Indian symbols that the hub serves (REQ-INHUB-001) currently get history and polled snapshots only. The hub now serves OpenTrader's live stream protocol for them (market-data-hub `specs/market-stream.md`, STR-DOC) on one route only, `<hub>/market/v1/stream/rt`, for tokens with the `stream:rt` scope, which only a hub admin grants. The hub has no delayed route. A user without `stream:rt` gets no stream, and the app keeps polling the hub's snapshots as INHUB-DOC does. When the token holds `stream:rt`, the app keeps one stream session to the hub beside its gateway session. It reuses the stream client that upstream reworked (`crates/core/src/data/market_stream`: auth message, subscribe diffing, reconnect, pings), pointed at the hub with the hub token (HSI-DOC): the signed-in session token, or, only while signed out, the token pasted in Settings.

Real-time access is not bought. Upstream's paid live-data pass, offer prices, checkout and "signed in elsewhere" flow do not apply to the hub. Where upstream offers live data, this app tells the user to ask their hub admin.

Non-goals: a delayed hub stream (the hub serves none), US symbols (they stay on the app's gateway stream and its tier), seconds bars and tick charts for hub symbols (the hub serves no `bar1s` or `ticks` channel), symbols a data plugin serves (the plugin's live quotes keep REQ-PERF-003), any payment.

<!-- id: REQ-HLS-001 -->
## A hub symbol's live data MUST come from the hub's real-time stream only when the token holds stream:rt

A symbol is a hub symbol when REQ-INHUB-001 routes it to the hub. Its live data never comes from the app's gateway stream. Whether a stream runs is decided by the hub token's scopes (HSI-DOC). With `stream:rt` the app connects to `<hub>/market/v1/stream/rt`. Without it (with `stream:read` only, or no stream scope), it opens no stream and never connects to `<hub>/market/v1/stream`, and the hub symbol's quotes are polled from the hub's snapshots as INHUB-DOC does. `https` addresses connect over `wss`, and an `http` address on this computer over `ws`. The token goes only in the first `{"op":"auth","token":…}` message, never in the URL, a log line or an error text (REQ-INHUB-006). When the real-time route answers `NOT_ENTITLED`, or later sends `status` `downgraded`, the app closes the hub session and drops to polling at once, and does not reconnect until the token holds `stream:rt` again. In the browser version the page never holds a hub token: the fork's web server keeps the hub session and sends the `auth` message server-side.


implementations:
  - src-tauri/crates/core/src/data/market_stream/hub.rs:spawn_hub
  - src-tauri/crates/core/src/data/market_stream/hub.rs:stream_url
  - src-tauri/crates/core/src/data/market_stream/hub.rs:Task.session
  - src-tauri/crates/core/src/data/market_stream/hub.rs:Task.poll
  - src-tauri/crates/core/src/data/market_stream/hub.rs:note
  - src-tauri/src/hub_live.rs:init
  - src-tauri/src/hub_live.rs:config_of
  - src-tauri/src/commands/realtime.rs:split
  - src-tauri/src/hub_market.rs:live_snapshots
  - src-tauri/crates/server/src/hub_stream.rs:stream
  - src-tauri/crates/server/src/hub_stream.rs:relay

verifies:
  - src-tauri/crates/core/src/data/market_stream/hub.rs:a_stream_rt_token_opens_the_real_time_route_with_the_auth_message_first
  - src-tauri/crates/core/src/data/market_stream/hub.rs:without_stream_rt_no_stream_opens_and_snapshots_are_polled
  - src-tauri/crates/core/src/data/market_stream/hub.rs:downgraded_ends_the_session_and_polls_without_reconnecting
  - src-tauri/crates/core/src/data/market_stream/hub.rs:not_entitled_polls_until_the_token_changes
  - src-tauri/crates/core/src/data/market_stream/hub.rs:no_log_line_or_event_holds_the_token
  - src-tauri/src/commands/realtime.rs:hub_symbols_go_to_the_hub_task_only
  - src-tauri/src/hub_market.rs:polls_bulk_snapshots_for_the_live_views
  - src-tauri/crates/server/src/hub_auth.rs:the_page_streams_through_the_server_which_authenticates

**Acceptance**
<!-- id: REQ-HLS-001.A1 -->
- With a token whose scopes include `stream:rt` and a chart on `NSE:RELIANCE`, the app opens `wss://<hub>/market/v1/stream/rt`, and its first message is the `auth` op carrying the token. A chart on `NASDAQ:AAPL` adds nothing to the hub session.
<!-- id: REQ-HLS-001.A2 -->
- With `stream:read` only, or with no stream scope, the app opens no hub stream (no connection to `/market/v1/stream` or `/market/v1/stream/rt`), and the watchlist's `NSE:RELIANCE` still updates from polled snapshots.
<!-- id: REQ-HLS-001.A3 -->
- A `[{"type":"status","status":"downgraded","reason":"revoked"}]` on the real-time route ends the hub session, and the subscribed hub symbols update from polled snapshots from the next poll, with no reconnect attempt to any hub stream route.
<!-- id: REQ-HLS-001.A4 -->
- No log line, event or error text of the hub stream contains the token.
<!-- id: REQ-HLS-001.A5 -->
- A symbol a data plugin serves (`NSE:RELIANCE` with the broker plugin on) is not subscribed on the hub stream.

<!-- id: REQ-HLS-002 -->
## Hub subscriptions MUST name full Indian tickers and stay within the hub's channel limit

A hub channel names the symbol in its full app form, `<kind>:EXCH:SYM` (`bar1m:NSE:NIFTY_50`), because the same symbol trades on several Indian exchanges. A hub message's `ticker` maps back to the app's symbols by that full form, not by upstream's exchange-stripped ticker. Charted symbols get `bar1m` (the hub has no seconds bars), `trade` and `quote`. Level 1 symbols (Scalping Desk) get `quote`. Watchlist symbols get `trade`. The app sends at most 490 channels per session: charts first, then level 1, then watchlists, the same list always giving the same channels. A channel the hub refuses (`INVALID_CHANNEL`, `SUBSCRIPTION_LIMIT`) is logged and left out, and the session goes on.


implementations:
  - src-tauri/crates/core/src/data/market_stream/hub.rs:hub_channels
  - src-tauri/crates/core/src/data/market_stream/hub.rs:hub_ticker
  - src-tauri/crates/core/src/data/market_stream/hub.rs:named
  - src-tauri/crates/core/src/data/market_stream/hub.rs:Task.handle
  - src-tauri/crates/core/src/data/market_stream/hub.rs:send_changes

verifies:
  - src-tauri/crates/core/src/data/market_stream/hub.rs:channels_name_full_tickers_charts_first_within_the_cap
  - src-tauri/crates/core/src/data/market_stream/hub.rs:messages_map_back_by_full_ticker_and_a_refused_channel_is_left_out

**Acceptance**
<!-- id: REQ-HLS-002.A1 -->
- A chart on `NSE:RELIANCE` and a watchlist holding `BSE:RELIANCE` subscribe `bar1m:NSE:RELIANCE`, `trade:NSE:RELIANCE`, `quote:NSE:RELIANCE` and `trade:BSE:RELIANCE`. A `trade` message with `ticker` `BSE:RELIANCE` updates only the BSE row.
<!-- id: REQ-HLS-002.A2 -->
- With one chart and 1 000 watchlist symbols, the session holds exactly 490 channels, including the chart's three.
<!-- id: REQ-HLS-002.A3 -->
- Closing the last chart on a symbol unsubscribes its `bar1m` and `quote` channels, and keeps `trade` while a watchlist still lists it.
<!-- id: REQ-HLS-002.A4 -->
- A channel the hub refuses with `INVALID_CHANNEL` is not retried in that session, no other channel is unsubscribed, and the session is not closed.

<!-- id: REQ-HLS-003 -->
## Hub live bars, trades and quotes MUST reach the views through the app's quote batching

The hub stream's updates go to the views the way a data plugin's do (REQ-PERF-003). The newest bar per symbol goes about once a display frame (16 ms), and only to the windows whose charts show that symbol. A bar whose minute is over goes at once with its last values. The newest trade per symbol goes to every window every 100 ms. The newest quote per symbol goes once per flush, to the windows that chart the symbol or hold it in a level 1 view. The host's alert engine still gets every trade as it comes. A trade updates the watchlist's last price, and its change against the previous close of the hub's latest snapshot (REQ-INHUB-004). Until a snapshot is known, the change stays as it was.


implementations:
  - src-tauri/crates/core/src/data/market_stream/hub.rs:Task.handle
  - src-tauri/crates/core/src/data/market_stream/hub.rs:change_of
  - src-tauri/crates/core/src/data/market_stream/events.rs:Pending

verifies:
  - src-tauri/crates/core/src/data/market_stream/hub.rs:bars_reach_their_chart_once_per_flush
  - src-tauri/crates/core/src/data/market_stream/hub.rs:trades_carry_their_change_against_the_previous_close
  - src-tauri/crates/core/src/data/market_stream/hub.rs:quotes_reach_charts_and_level_1_with_their_sides
  - src-tauri/crates/core/src/data/market_stream/hub.rs:the_polled_quotes_come_from_one_poll

**Acceptance**
<!-- id: REQ-HLS-003.A1 -->
- Twenty `bar1m` messages of one symbol within 16 ms reach its chart window as one bar with the last values. A window not charting it gets none.
<!-- id: REQ-HLS-003.A2 -->
- A `bar1m` message with a new `t` sends the previous minute's bar at once.
<!-- id: REQ-HLS-003.A3 -->
- Five `trade` messages within 100 ms send one trade event per symbol with the last `p`. With a snapshot `prev.c` of 100, a trade at 105 shows change 5 and 5%.
<!-- id: REQ-HLS-003.A4 -->
- A `quote` with `bid` 100.5, `ask` 100.6 and `bidExchange` `XNSE` reaches the chart's bid/ask lines and the level 1 view with those values. A `null` side clears only that side.
<!-- id: REQ-HLS-003.A5 -->
- A trade for a symbol with no known snapshot updates the last price and leaves the change unchanged: no change is computed against 0.

<!-- id: REQ-HLS-004 -->
## The hub session MUST notice a silent connection and reconnect

The session pings every 20 s. Once the hub has answered a ping, 50 s with no frame at all ends the session (upstream a4baafbf). A quiet market, whose pings are answered, keeps it. A connection not up within 20 s is given up. Reconnects back off from 1 s to 30 s, doubling, and a clean close resets the backoff. Each new session replays the current subscriptions. Before the token expires, the session sends the token renewed through HSI-DOC as a new `auth` message on the open socket, without reconnecting.


implementations:
  - src-tauri/crates/core/src/data/market_stream/hub.rs:Task.run
  - src-tauri/crates/core/src/data/market_stream/hub.rs:Task.session
  - src-tauri/crates/core/src/data/market_stream/hub.rs:TIMING

verifies:
  - src-tauri/crates/core/src/data/market_stream/hub.rs:a_silent_hub_ends_the_session_and_the_next_replays_the_channels
  - src-tauri/crates/core/src/data/market_stream/hub.rs:a_quiet_market_keeps_one_session
  - src-tauri/crates/core/src/data/market_stream/hub.rs:a_refreshed_token_is_sent_on_the_open_socket
  - src-tauri/crates/core/src/data/market_stream/hub.rs:failed_connects_back_off_doubling

**Acceptance**
<!-- id: REQ-HLS-004.A1 -->
- A test hub that answers pings for a while and then holds the socket silent ends the session within 50 s plus one ping interval, and a new session subscribes the same channels.
<!-- id: REQ-HLS-004.A2 -->
- A test hub that answers pings but sends no data for 5 minutes keeps a single session.
<!-- id: REQ-HLS-004.A3 -->
- After the sign-in token is refreshed, the open session sends one `auth` message with the new token and is not reconnected.
<!-- id: REQ-HLS-004.A4 -->
- Three failed connects in a row wait 1 s, 2 s and 4 s before the next attempt.

<!-- id: REQ-HLS-005 -->
## The title-bar badge MUST show the hub tier from the token's scopes when a window starts

For a focused chart on a hub symbol, the badge (REQ-DATA-BADGE-001) reads "Real-time" when the hub's real-time session is up, and "Polled (not live)" when no hub stream runs. There is no delayed tier for hub symbols. The backend keeps the current hub tier: from the hub token's scopes (HSI-DOC), updated by the stream's refusals and `downgraded` status. Each window reads it at start and then follows the tier events. So a window opened after the session came up shows "Real-time" at once (upstream 6ca1a50c). While the first real-time session is being made, the badge shows no tier, for at most 20 s. A hub symbol's session
lists the hub's intervals, which does not make it a data plugin's: its chart shows the plugin badge only while a data
plugin owns its exchange (fixed 27/12/2026, found in the GUI tests: it read "Plugin data").


implementations:
  - src-tauri/crates/core/src/data/market_stream/hub.rs:HubTier
  - src-tauri/crates/core/src/data/market_stream/hub.rs:Task.set_tier
  - src-tauri/src/hub_live.rs:hub_live_tier
  - src/data/hub/live.ts:initHubTier
  - src/window/shell/data-source-badge.ts:dataBadge
  - src/window/shell/data-source-badge.ts:chartFromPlugin
  - src/window/shell/TabPanelActions.tsx:TabPanelActions

verifies:
  - src-tauri/crates/core/src/data/market_stream/hub.rs:the_tier_follows_the_session
  - src-tauri/crates/core/src/data/market_stream/hub.rs:downgraded_ends_the_session_and_polls_without_reconnecting
  - src/data/hub/__tests__/live.test.ts:is read when a window starts, without waiting for an event (A1), then follows the events (A3)
  - src/window/shell/__tests__/data-source-badge.test.ts:shows a hub symbol's tier: real-time, or polled, never delayed (REQ-HLS-005.A1, A2, A3)
  - src/window/shell/__tests__/data-source-badge.test.ts:keeps the app's own badge for a symbol that is not the hub's, whatever the hub tier (REQ-HLS-005.A4)
  - src/window/shell/__tests__/data-source-badge.test.ts:shows the hub tier for a hub symbol whose exchange no plugin owns

**Acceptance**
<!-- id: REQ-HLS-005.A1 -->
- With a `stream:rt` token and a real-time session up, a second window opened on a chart of `NSE:RELIANCE` shows "Real-time" without waiting for a tier event.
<!-- id: REQ-HLS-005.A2 -->
- With a `stream:read`-only token, or with no stream scope, the badge reads "Polled (not live)" and never "Delayed 15 min".
<!-- id: REQ-HLS-005.A3 -->
- After a `downgraded` status, every open window's badge changes from "Real-time" to "Polled (not live)" within 1 s.
<!-- id: REQ-HLS-005.A4 -->
- A focused chart on `NASDAQ:AAPL` keeps the app's own gateway badge, whatever the hub tier.

<!-- id: REQ-HLS-006 -->
## The live-data offer MUST point to the hub admin, with no price and no payment

Upstream's live-data dialog and its one-time reminder (fc8641cd, 7cf6bdd5, d02ee339) become a notice for hub users without `stream:rt`. It says that real-time Indian market data is granted by the hub admin, and it has one action that opens the hub portal's address in the browser, plus Skip. It shows no price, plan, end date, checkout or sign-in-for-live-data button. It makes no request to upstream's accounts server (`/paid`, `/me/plan`, `/auth/pass`). It is shown once, the first time a hub-signed-in user without `stream:rt` opens a chart on a hub symbol. It is shown again once, a week later, if the token still lacks `stream:rt`. Clicking the badge while polled opens it too. It never appears while the token has `stream:rt`.


implementations:
  - src/window/hub/hub-live-notice.ts:maybeShowHubLiveNotice
  - src/window/hub/hub-live-notice.ts:showHubLiveNotice
  - src/window/hub/hub-live-notice.ts:noticeDue

verifies:
  - src/window/hub/__tests__/hub-live-notice.test.ts:is shown the first time, and its action opens the hub portal, with no other request (A1)
  - src/window/hub/__tests__/hub-live-notice.test.ts:names no price, plan or date (A2)
  - src/window/hub/__tests__/hub-live-notice.test.ts:comes back once on day 7, never a third time (A3)
  - src/window/hub/__tests__/hub-live-notice.test.ts:never shows with stream:rt, nor to a user not signed in to the hub (A4)

**Acceptance**
<!-- id: REQ-HLS-006.A1 -->
- A hub-signed-in user without `stream:rt` who opens a chart on `NSE:RELIANCE` for the first time sees the notice. Its action opens `<hub address>/` in the system browser, and no network request goes to the upstream accounts server.
<!-- id: REQ-HLS-006.A2 -->
- The notice contains no currency amount, no plan name and no date.
<!-- id: REQ-HLS-006.A3 -->
- Dismissed on day 0, it shows again on day 7 if the token still lacks `stream:rt`, and never a third time unprompted.
<!-- id: REQ-HLS-006.A4 -->
- With a `stream:rt` token, neither the first notice nor the reminder is shown.
