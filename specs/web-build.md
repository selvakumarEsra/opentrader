---
id: WEBB-DOC
title: The browser version and its web server, behind hub sign-in
owner: "@selvakumar"
priority: high
version: 2
depends_on: [HSI-DOC, INHUB-DOC]
---

<!-- id: WEBB-DOC -->
# The browser version and its web server, behind hub sign-in

The browser version is the app built with `npm run build:web` (`vite build --mode web`, into `dist-web`), served with
its `/api` by the fork's web server `src-tauri/crates/server` (`opentrader-server`): `POST /api/invoke/<command>`,
the `/api/events` WebSocket, `/api/poll`, `/api/ticker-icon/…` and `/api/health`, over the same core as the desktop
app. Upstream runs it as a public demo; the fork runs it on the owner's market data hub (market-data-hub
`specs/web-app-hosting.md`, WEB-DOC, workstream HUB-8), on a subdomain of the hub's origin (`app.<hub host>`), for
the hub's portal users whom an admin granted the app scope `web` (off by default), because the server holds the
OpenTrader gateway token that pays for US data.

This document is the server's and the web build's side of that:
- a hub sign-in gate in front of every page and call, as a client of the hub portal's browser OAuth flow
  (market-data-hub ASI-DOC, MOA-DOC); the server session is the browser version's only sign-in;
- the page reaching the hub only through the server, which attaches the signed-in user's token server-side;
- Indian listings from the hub with a hub token held by the server (INHUB-DOC);
- the upstream server hardening the fork cherry-picks (assessment rows 179, 234, 237, 239 to 248 and 250);
- the web build's feature switches (rows 151, 154);
- the container image's limits (row 228, the Dockerfile part).

Upstream's numbers are kept: they were measured on a 1 GiB, 4 GB-disk container, the size the hub gives it (REQ-WEB-007).

Non-goals: anonymous or demo access; the desktop app's behaviour (unchanged by every requirement here); community,
account sync and alerts in the web build before their hub modules exist; deploying the server (the hub's release does
it, WEB-DOC); a sign-in of the page's own (pop-up, return page or a hub token in page memory or browser storage):
the owner decided on 26/12/2026 that the page never holds hub tokens, so the desktop's sign-in flow (HSI-DOC) is not
used by the web build.

Test plan: Rust tests in `src-tauri/crates/server` against a stub hub (authorize redirect, token, userinfo, Market
API) and a stub gateway, as upstream's server tests do (raw HTTP requests to a served instance); vitest for the page's
switches and the old-build reload; one end-to-end run of the image against a hub in `pgtest`. `scripts/e2e-hub/run.sh`
runs the server binary against the hub's e2e stack on one computer (README there).

<!-- id: REQ-WEBB-001 -->
## The web server MUST serve no page, file or data without a hub sign-in session

Every route needs a valid server session (REQ-WEBB-002) except `/api/health`, the sign-in return address and the
metrics listener (REQ-WEBB-014). Without one:
- a page navigation (`GET` of the app, its files or an unknown path) answers a redirect that starts sign-in;
- `/api/invoke/…`, `/api/poll` and `/api/ticker-icon/…` answer `401` with no data;
- an `/api/events` upgrade is refused before the upgrade.

implementations:
  - src-tauri/crates/server/src/main.rs:gate
  - src-tauri/crates/server/src/main.rs:app
  - src-tauri/crates/server/src/hub_auth.rs:HubAuth

verifies:
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_001_a1_a2_a3_nothing_is_served_without_a_session
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_001_a4_a_cookie_that_does_not_verify_or_whose_session_ended_is_no_session

**Acceptance**
<!-- id: REQ-WEBB-001.A1 -->
- Without a session cookie, `GET /` and `GET /assets/<any built file>` answer `302` to the hub's authorize URL; neither body holds app code.
<!-- id: REQ-WEBB-001.A2 -->
- Without a session, `POST /api/invoke/get_daily_history` answers `401`, and the stub gateway and stub hub receive no request.
<!-- id: REQ-WEBB-001.A3 -->
- Without a session, a WebSocket upgrade to `/api/events?client=a` answers `401` and no socket opens.
<!-- id: REQ-WEBB-001.A4 -->
- A cookie whose seal does not verify, or whose session has ended, is treated as no session.

<!-- id: REQ-WEBB-002 -->
## The web server MUST sign visitors in through the hub portal's browser OAuth flow

The server is the hub's public client `opentrader-web` (REQ-ASI-001). A navigation without a session is redirected to
the hub's authorize endpoint with a fresh `state`, an S256 `code_challenge` (REQ-MOA-005), the scopes
`web sync:rw community:rw stream:rt` and the server's sign-in return address, which the hub operator registered for
that client (REQ-ASI-003). A grant whose `scope` lacks `web` sets no session: the server revokes it and shows a page
saying to ask the hub admin for browser access. On return the server checks `state`,
exchanges the code with its verifier at the token endpoint (REQ-MOA-006), and sets its own session cookie: not
readable by page scripts, sent only over HTTPS, `SameSite=Lax`, sealed with a key from the server's configuration.
The hub's access and refresh tokens stay on the server, and the visitor lands on the page that started sign-in.

implementations:
  - src-tauri/crates/server/src/hub_auth.rs:HubAuth
  - src-tauri/crates/server/src/hub_auth.rs:callback
  - src-tauri/crates/server/src/hub_auth.rs:local_target
  - src-tauri/crates/server/src/hub_auth.rs:hmac

verifies:
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_002_a1_the_authorize_redirect
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_002_a2_unknown_reused_or_declined_answers_set_no_session
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_002_a3_the_cookie_and_no_token_in_any_answer
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_002_a4_the_visitor_lands_where_sign_in_started
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_002_a5_a_grant_without_web_sets_no_session

**Acceptance**
<!-- id: REQ-WEBB-002.A1 -->
- The authorize redirect carries `client_id=opentrader-web`, `response_type=code`, `code_challenge_method=S256`, `scope=web sync:rw community:rw stream:rt`, a `state` of at least 128 random bits and the configured return address.
<!-- id: REQ-WEBB-002.A2 -->
- A return with an unknown or reused `state`, or with `error=access_denied`, sets no session and shows a page offering to sign in again.
<!-- id: REQ-WEBB-002.A3 -->
- After a successful return, the `Set-Cookie` has `HttpOnly`, `Secure` and `SameSite=Lax`; no response the browser receives holds the hub's access or refresh token.
<!-- id: REQ-WEBB-002.A4 -->
- A visitor who opened `/?symbol=NSE:RELIANCE` signed out lands on `/?symbol=NSE:RELIANCE` after sign-in; a return target on another origin is replaced by `/`.
<!-- id: REQ-WEBB-002.A5 -->
- When the stub hub's token answer has `scope` `sync:rw community:rw` (no `web`), no session cookie is set, the grant is revoked at the stub hub, and the visitor sees the "ask your hub admin" page; `POST /api/invoke/get_daily_history` still answers `401`.

<!-- id: REQ-WEBB-003 -->
## A web session MUST end when its hub grant ends or ages out

The server re-checks each session's grant with the hub's user-info endpoint (REQ-ASI-011) at least every 5 minutes
while the session is used, refreshing the access token when it expires (REQ-MOA-006). A `401` from either, or a
refresh refused with `invalid_grant`, ends the session. Sessions also follow the portal's web-session lifetimes
(REQ-PRT-005): 12 hours without use, 7 days at most. Sign-out in the web app revokes the grant at the hub (REQ-MOA-007)
and ends the session. Once account sync is switched on (REQ-WEBB-019), signing out first asks the user to confirm that
the synced data stored in this browser will be removed, and on confirmation removes it from the browser's storage;
cancelling keeps the user signed in and the data in place. The copy on the hub is untouched.

implementations:
  - src-tauri/crates/server/src/hub_auth.rs:HubAuth
  - src-tauri/crates/server/src/hub_auth.rs:Lifetimes
  - src-tauri/crates/server/src/hub_auth.rs:sign_out
  - src-tauri/crates/server/src/main.rs:run_events
  - src/web/server.ts:signInAgain
  - src/data/cloud-sync/index.ts:signOutOfHub
  - src/window/shell/hub-sign-out.ts:signOutFromHub
  - src/data/community/session.ts:signOut

verifies:
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_003_a1_a_revoked_grant_ends_the_session_and_its_socket
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_003_a2_idle_and_old_sessions_end
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_003_a2_the_lifetimes_are_the_portals
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_003_a3_sign_out_revokes_and_the_old_cookie_fails
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_003_a4_an_unreachable_hub_ends_a_session_only_after_its_grace
  - src/web/__tests__/sign-in-again.test.ts
  - src/data/cloud-sync/__tests__/hub-sync-web.test.ts:signs out without asking when no synced data is in the browser, keeping the browser's own data
  - src/data/cloud-sync/__tests__/hub-sync-web.test.ts:with sync on and synced watchlists, asks; cancel keeps all, confirm removes them and deletes nothing at the hub
  - src/data/cloud-sync/__tests__/hub-sync-web.test.ts:the Community's sign-out takes the same flow

**Acceptance**
<!-- id: REQ-WEBB-003.A1 -->
- After the stub hub starts answering `401` `token_revoked` on user-info, the session's next call more than 5 minutes after its last check answers `401`, and its open `/api/events` socket is closed.
<!-- id: REQ-WEBB-003.A2 -->
- A session unused for 12 hours, or 7 days old, answers `401` on its next call.
<!-- id: REQ-WEBB-003.A3 -->
- Sign-out calls the hub's revocation endpoint and clears the cookie; replaying the old cookie answers `401`.
<!-- id: REQ-WEBB-003.A4 -->
- With the hub unreachable, an existing session keeps working until its next re-check fails for 15 minutes in a row; no new session can start.
<!-- id: REQ-WEBB-003.A5 -->
- With sync on and synced watchlists in the browser's storage, Sign out shows a confirmation; cancelling leaves the session and the stored data unchanged, and confirming leaves no synced data in the browser's storage and makes no delete request for the hub's copy.

Note (27/12/2026): every Sign out of the web app (Settings > Sync, the Community's menu and Account view) is the one
flow of account sync's sign-out (REQ-ASYNC-011, `signOutOfHub`). It asks only when synced data is in the browser (a
sync state is stored, so sync was on here); without it, it signs out at once and removes nothing.

<!-- id: REQ-WEBB-004 -->
## The web server MUST read Indian listings from the hub with its own hub token

The server routes symbols as the desktop app does (REQ-INHUB-001): an Indian exchange goes to the hub's Market API,
everything else to the OpenTrader gateway. The hub's address and token come from the server's configuration, not from
any visitor, and the token is never sent to a page or written to a log. The page's Settings > Market data hub is not
offered in the web build, and the server refuses page commands that would change a data source for every visitor
(the hub address or token, the gateway token).

implementations:
  - src-tauri/crates/server/src/hub_market.rs:Market
  - src-tauri/crates/server/src/invoke.rs:india
  - src-tauri/crates/server/src/invoke.rs:handle

verifies:
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_004_a1_a4_indian_listings_go_to_the_hub_with_the_servers_token
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_004_a2_without_a_hub_an_indian_symbol_is_an_error_naming_it
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_004_a3_data_source_commands_are_refused

**Acceptance**
<!-- id: REQ-WEBB-004.A1 -->
- With the hub configured, `get_daily_history` for `NSE:RELIANCE` reaches the stub hub's `/market/v1/bars` with the configured token; `NASDAQ:AAPL` reaches the stub gateway only.

Note: the stub gateway is the core's `stub-gateway` feature (`gateway::use_stub`), on only in the server's tests.
<!-- id: REQ-WEBB-004.A2 -->
- Without a hub configured, an Indian symbol answers an error naming the missing hub, and no request for it goes to the OpenTrader gateway.
<!-- id: REQ-WEBB-004.A3 -->
- `POST /api/invoke/hub_use_market` (or any command setting the hub address or a token) answers `403`, and the next visitor's routing is unchanged.
<!-- id: REQ-WEBB-004.A4 -->
- No response body or header, and no log line, of a session that loaded an Indian chart contains the hub token.

<!-- id: REQ-WEBB-005 -->
## The memory held by history answers under way MUST be bounded

As upstream (rows 239, 246, 247; ad804851, c91d0c95, 04b9664f): the bars held by answers under way are counted at
their peak size, and their total is at most 400 000 bars (about 240 MB, `OPENTRADER_MAX_HISTORY_BARS`), one address at
most half of it. One answer holds at most 200 000 bars; the page asks for the rest of a longer window and joins the
parts, so a chart, study or backtest gets its window whole or an error it retries. A call waits for room up to a
minute. Screener scans, the themes index, a company's statements and segments, searches and a field's values take
part in the same total. A visitor that stops reading its answer is let go after 30 seconds.

implementations:
  - src-tauri/crates/server/src/history_room.rs:HistoryRoom
  - src-tauri/crates/server/src/invoke.rs:handle
  - src/web/server.ts:post

verifies:
  - src-tauri/crates/server/src/history_room.rs:an_address_waits_for_its_own_room_and_leaves_the_others_theirs
  - src-tauri/crates/server/src/history_room.rs:no_answer_holds_more_than_its_most
  - src-tauri/crates/server/src/history_room.rs:a_visitor_that_stops_reading_gives_its_room_back
  - src-tauri/crates/server/src/history_room.rs:the_room_is_held_until_the_answer_is_sent
  - src-tauri/crates/server/src/invoke.rs:an_answer_in_part_says_what_is_left
  - src-tauri/crates/core/src/history/tests.rs:the_parts_of_a_window_make_the_whole
  - src/web/__tests__/server.test.ts

**Acceptance**
<!-- id: REQ-WEBB-005.A1 -->
- With the total set to 100 000, two concurrent 60 000-bar daily histories from two addresses are answered one after the other, both complete.
<!-- id: REQ-WEBB-005.A2 -->
- A 300 000-bar minute window reaches the page as two or more answers of at most 200 000 bars, and the chart shows all 300 000 bars.
<!-- id: REQ-WEBB-005.A3 -->
- A call still without room after a minute answers an error the page shows with a retry, and the total in use returns to 0 once no answer is under way.
<!-- id: REQ-WEBB-005.A4 -->
- A visitor that requests a history and reads none of it is disconnected within 35 seconds, and its share of the total is freed.

<!-- id: REQ-WEBB-006 -->
## A history call MUST span a bounded number of days

As upstream (rows 234, 246; 4fea8af1, c91d0c95): a daily or minute history spans at most 10 000 trading days, and a
seconds history at most 110 days per second of bar size, never more than 2 400, and 207 sessions in one answer. The
walk through the trading calendar sizes its memory from the bounded span, not from the number received.

implementations:
  - src-tauri/crates/server/src/history_room.rs:max_days
  - src-tauri/crates/core/src/data/trading_calendar.rs
  - src-tauri/crates/core/src/data/calendar.rs

verifies:
  - src-tauri/crates/core/tests/history_window_memory.rs:a_huge_day_count_asks_for_no_huge_buffer
  - src-tauri/crates/server/src/invoke.rs:a_history_call_is_sized_by_its_window
  - src-tauri/crates/server/src/history_room.rs:the_usual_windows_of_the_app_are_one_answer

**Acceptance**
<!-- id: REQ-WEBB-006.A1 -->
- `get_daily_history` with `days` 4 000 000 000 answers at most 10 000 trading days, without the server's memory growing by more than one answer's bars.
<!-- id: REQ-WEBB-006.A2 -->
- A 10-second history asking for 5 000 days spans at most 1 100 days.
<!-- id: REQ-WEBB-006.A3 -->
- The desktop app's history calls are unchanged by these bounds.

<!-- id: REQ-WEBB-007 -->
## Screener scans MUST be bounded in size and run in turns off the serving thread

As upstream (rows 240, 245; 6545710a, 710406c2): a scan has at most 500 columns, 200 filters with 2 000 values in all,
20 000 symbols and 2 800 000 values answered, and waits for its share of the history memory (REQ-WEBB-005). Scans run
beside the thread that serves calls and live events, at most one at a time per address and two in all; the others
wait their turn.

implementations:
  - src-tauri/crates/server/src/invoke.rs:scan_size

verifies:
  - src-tauri/crates/server/src/invoke.rs:a_scan_is_bounded_and_the_app_s_own_pass
  - src-tauri/crates/server/src/invoke.rs:one_scan_of_an_address_runs_at_a_time_and_the_server_goes_on

**Acceptance**
<!-- id: REQ-WEBB-007.A1 -->
- A scan with 501 columns, or 201 filters, or 20 001 symbols answers an error and runs no scan.
<!-- id: REQ-WEBB-007.A2 -->
- While two long scans run, a third waits, and `server_clock` from another visitor is answered within 100 ms.
<!-- id: REQ-WEBB-007.A3 -->
- A second scan from the same address starts only after its first ends.

<!-- id: REQ-WEBB-008 -->
## A visitor's subscriptions MUST be bounded in names, symbols and screener panels

As upstream (row 237; f27c5c47): a chart pane or screener panel name is at most 512 bytes, a streamed symbol at most
64, and a visitor holds at most 64 screener panels open. These join the existing bounds of 16 panes and 500 watchlist
symbols per visitor.

implementations:
  - src-tauri/crates/server/src/clients.rs:valid_name
  - src-tauri/crates/server/src/clients.rs:valid_symbol

verifies:
  - src-tauri/crates/server/src/clients.rs:names_and_symbols_of_the_app_are_kept_and_endless_ones_are_not
  - src-tauri/crates/server/src/clients.rs:a_client_holds_a_bounded_number_of_screener_panels
  - src-tauri/crates/server/src/invoke.rs:long_names_of_subscriptions_are_refused

**Acceptance**
<!-- id: REQ-WEBB-008.A1 -->
- A subscription with a 513-byte pane name, or a 65-byte symbol, is refused with an error and adds nothing.
<!-- id: REQ-WEBB-008.A2 -->
- A visitor's 65th open screener panel is refused; closing one lets the next open.

<!-- id: REQ-WEBB-009 -->
## Visitors connected from one address MUST be capped

As upstream (row 241; d1ef91c2): at most 100 visitors at once from one address by default
(`OPENTRADER_MAX_CLIENTS_PER_ADDRESS`), within the existing 500 in all. Each connection of a visitor counts, an IPv6
/64 network counts as one address, and one poll of a poll session waits at a time. The address is the one the hub's
tunnel reports for the visitor, never a value the visitor wrote in `X-Forwarded-For` alone.

implementations:
  - src-tauri/crates/server/src/limits.rs:PerAddress
  - src-tauri/crates/server/src/limits.rs:client_ip

verifies:
  - src-tauri/crates/server/src/main.rs:an_address_opens_a_bounded_number_of_connections
  - src-tauri/crates/server/src/limits.rs:ip_from_proxy_headers
  - src-tauri/crates/server/src/main.rs:one_poll_of_a_session_waits_at_a_time

**Acceptance**
<!-- id: REQ-WEBB-009.A1 -->
- With the cap set to 2, a third connection from one address is refused with `503` and the "too many visitors" message; another address connects.
<!-- id: REQ-WEBB-009.A2 -->
- Two addresses in one IPv6 /64 count together.
<!-- id: REQ-WEBB-009.A3 -->
- A second concurrent `/api/poll` of one session waits until the first returns.

<!-- id: REQ-WEBB-010 -->
## Calls MUST be counted before their body is read, with bounded bodies and calls under way per address

As upstream (row 244; 55918bf1): a command or a ticker logo counts against its address's rate before its body is
read. A body is at most 64 KB (256 KB for a scan) and has 30 seconds to arrive. An address has at most 128 calls under
way, each until its answer, compressed, is sent.

implementations:
  - src-tauri/crates/server/src/main.rs:front

verifies:
  - src-tauri/crates/server/src/main.rs:a_body_has_a_longest_length
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_010_a2_a_body_that_does_not_arrive_in_30_seconds_answers_408
  - src-tauri/crates/server/src/main.rs:an_address_has_a_bounded_number_of_calls_under_way
  - src-tauri/crates/server/src/main.rs:a_command_is_counted_before_its_body_is_read

**Acceptance**
<!-- id: REQ-WEBB-010.A1 -->
- A command with a body of 64 KB + 1 answers `413`; a scan with 256 KB + 1 answers `413`; one of exactly 64 KB is read.
<!-- id: REQ-WEBB-010.A2 -->
- A call whose body does not arrive in 30 seconds answers `408`.
<!-- id: REQ-WEBB-010.A3 -->
- With the cap set to 1, a second call from an address while its first is under way answers `429` with "(RATE_LIMITED)", and its body was not read.

<!-- id: REQ-WEBB-011 -->
## A visitor's WebSocket messages MUST be at most 4 KB

As upstream (row 242; 0e18e375): the page sends nothing on `/api/events`, so a message or frame above 4 KB closes the
socket, and each connection's read buffer is 4 KB.

implementations:
  - src-tauri/crates/server/src/main.rs:events

verifies:
  - src-tauri/crates/server/src/main.rs:a_large_message_of_a_visitor_ends_its_connection
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_011_a2_a3_a_4_kb_message_is_taken_and_one_byte_more_is_not

**Acceptance**
<!-- id: REQ-WEBB-011.A1 -->
- A 100 000-byte message on `/api/events` closes the socket within 5 seconds.
<!-- id: REQ-WEBB-011.A2 -->
- A 4 KB message keeps the socket open and live events keep arriving.
<!-- id: REQ-WEBB-011.A3 -->
- A 4 KB + 1 message is refused: the socket closes and no further event is sent on it.

<!-- id: REQ-WEBB-012 -->
## Answers compressed on the fly MUST use gzip only and arrive whole

As upstream (rows 243, 250; eb216943, c41d74df): the server compresses its answers with gzip, never brotli, which held
10 to 20 MB per large answer. The page's built files keep their brotli and gzip copies made when the image is built.
A long answer sent compressed reaches the browser whole.

implementations:
  - src-tauri/crates/server/src/main.rs:compression
  - src-tauri/crates/server/src/history_room.rs:body

verifies:
  - src-tauri/crates/server/src/main.rs:answers_are_compressed_with_gzip
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_012_a2_a4_built_files_from_their_brotli_copy_answers_never_brotli

**Acceptance**
<!-- id: REQ-WEBB-012.A1 -->
- An `/api/invoke` answer requested with `Accept-Encoding: gzip, deflate, br, zstd` carries `Content-Encoding: gzip`.
<!-- id: REQ-WEBB-012.A2 -->
- A built `.js` file requested with `br` accepted is served from its brotli copy.
<!-- id: REQ-WEBB-012.A3 -->
- A 2 MB history answer sent gzip-compressed decompresses to the full JSON, and the chart shows every bar.
<!-- id: REQ-WEBB-012.A4 -->
- An `/api/invoke` answer requested with only `br` accepted is sent uncompressed; no answer compressed on the fly is ever brotli-encoded.

<!-- id: REQ-WEBB-013 -->
## The bars kept on disk MUST be capped, the files written longest ago deleted first

As upstream (row 248; 16f4be81): the server's disk cache of bars and archives takes at most 2 000 MB by default
(`OPENTRADER_CACHE_MB`, 0 = no limit). Over it, the files written longest ago are deleted first. The desktop app keeps
its cache as before.

implementations:
  - src-tauri/crates/core/src/data/market_rest/disk.rs:limit_disk_cache

verifies:
  - src-tauri/crates/core/src/data/market_rest/disk.rs:over_the_limit_the_oldest_files_go
  - src-tauri/crates/core/src/data/market_rest/disk.rs:nothing_is_counted_without_a_limit

**Acceptance**
<!-- id: REQ-WEBB-013.A1 -->
- With the cap set to 10 MB, loading histories that write 15 MB leaves the cache at most 10 MB plus one file, the oldest-written files gone.
<!-- id: REQ-WEBB-013.A2 -->
- A history whose cached file was deleted loads again from its source.
<!-- id: REQ-WEBB-013.A3 -->
- The desktop app with no cap set deletes no cache file.

<!-- id: REQ-WEBB-014 -->
## The web server MUST expose Prometheus metrics on a separate listener

For the hub's monitoring (REQ-WEB-008, REQ-WEB-009) the server serves metrics in the Prometheus text format on its own
listener, off unless configured, never on the public port. They cover answers by route and status, calls refused by
each limit (REQ-WEBB-007 to REQ-WEBB-011), visitors connected, history bars in use (REQ-WEBB-005) and the disk cache's
size and cap (REQ-WEBB-013). No label holds a user, an address, a session, a symbol or a token.

implementations:
  - src-tauri/crates/server/src/metrics.rs:Metrics
  - src-tauri/crates/server/src/main.rs:metrics_router

verifies:
  - src-tauri/crates/server/src/metrics.rs:renders_the_text_format_without_identifying_labels
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_014_a1_a2_metrics_on_their_own_listener_only

**Acceptance**
<!-- id: REQ-WEBB-014.A1 -->
- With the metrics listener configured, `GET /metrics` on it answers the text format; `GET /metrics` on the public port answers the sign-in gate (REQ-WEBB-001), never metrics.
<!-- id: REQ-WEBB-014.A2 -->
- After one call refused for its body size, the refused-calls series for that reason is 1.
<!-- id: REQ-WEBB-014.A3 -->
- No series has a label whose values include a user, an IP address, a symbol or a token.

<!-- id: REQ-WEBB-015 -->
## The server image MUST run unprivileged with two allocator pools

As upstream (row 228, Dockerfile part; 6374a587): the image limits the C allocator to two pools
(`MALLOC_ARENA_MAX=2`; measured 651 MB instead of 901 MB under the same load in a 1 GB container) and runs the server
as an unprivileged user with a writable cache volume.

implementations:
  - src-tauri/crates/server/Dockerfile

verifies:
  - src/data/__tests__/web-build.test.ts

**Acceptance**
<!-- id: REQ-WEBB-015.A1 -->
- The image's environment holds `MALLOC_ARENA_MAX=2`, and its user is not root.
<!-- id: REQ-WEBB-015.A2 -->
- Started with an empty named volume on its cache folder, the container writes cache files there.

<!-- id: REQ-WEBB-016 -->
## The health endpoint MUST answer healthy only when the server can serve

`GET /api/health` answers without a session (the hub's release waits on it, REQ-WEB-002). It answers `200` only when
the built frontend is present, the cache folder is writable, the OpenTrader gateway token, the hub address and token
and the sign-in configuration are set, and the session key is long enough. Otherwise it answers `503` naming what is
missing. Its body never holds a credential, a user or an address.

implementations:
  - src-tauri/crates/server/src/main.rs:health
  - src-tauri/crates/server/src/main.rs:Health

verifies:
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_016_a1_a2_health_answers_without_a_session
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_016_a3_a_read_only_cache_folder_is_unhealthy

**Acceptance**
<!-- id: REQ-WEBB-016.A1 -->
- With everything configured, `/api/health` answers `200` without a session cookie.
<!-- id: REQ-WEBB-016.A2 -->
- Without the OpenTrader gateway token, `/api/health` answers `503` naming the gateway token, and the body does not contain any configured value.
<!-- id: REQ-WEBB-016.A3 -->
- With the cache folder read-only, `/api/health` answers `503`.

<!-- id: REQ-WEBB-017 -->
## Each fork release MUST publish the web server image under its exact version

The hub deploys a pinned image (REQ-WEB-001), so a fork release tag `v<version>` (REQ-FORK-002) also builds the web
image (`npm run build:web`, then the server's Dockerfile) for `linux/arm64`, the hub's platform, and publishes it to
the fork's GitHub container registry as `opentrader-web:<version>`. A published version is never overwritten. The
build needs more than Node's default heap: the `build:web` script sets it (6 GiB) itself, so the same command builds on
every platform and in the workflow.

implementations:
  - .github/workflows/web-image.yml
  - .github/workflows/release.yml
  - package.json

verifies:
  - src/data/__tests__/web-build.test.ts

**Acceptance**
<!-- id: REQ-WEBB-017.A1 -->
- After the release of `v<version>`, `ghcr.io/selvakumaresra/opentrader-web:<version>` exists for `linux/arm64`.
<!-- id: REQ-WEBB-017.A2 -->
- Re-running the release workflow for a version whose image exists fails the image step and leaves the published image unchanged.
<!-- id: REQ-WEBB-017.A3 -->
- A failed image build leaves the app release a draft, as a failed plugin build does (REQ-FORK-002.A2).
<!-- id: REQ-WEBB-017.A4 -->
- `npm run build:web` completes on a computer whose Node has its default heap, with no `NODE_OPTIONS` set; the image workflow builds with that script.

<!-- id: REQ-WEBB-018 -->
## A page opened on an old build MUST reload itself once

As upstream (row 179; 4e7a2340): when code loaded on demand fails in the page's first 20 seconds and the server has a
new build, the page reloads by itself, once per tab. Later, or a second time, the new-build banner asks instead.

implementations:
  - src/data/new-build.ts:installNewBuildCheck

verifies:
  - src/data/__tests__/web-build.test.ts

**Acceptance**
<!-- id: REQ-WEBB-018.A1 -->
- A page 5 seconds old whose on-demand load fails while the server reports a new build reloads once.
<!-- id: REQ-WEBB-018.A2 -->
- The same failure after the reload, or in a page 30 seconds old, shows the banner and does not reload.
<!-- id: REQ-WEBB-018.A3 -->
- With the tab's session storage unavailable, the page does not reload.

<!-- id: REQ-WEBB-019 -->
## The web build MUST leave out community, account sync and alerts until their hub modules exist

As upstream (rows 151, 154; 5ab3a3a5, a2aa6c6c), each is one build switch, off in the web build: the community
(its tab, menus and share buttons; `VITE_COMMUNITY_ENABLED=0`, REQ-HSI-010), account sync, and alerts (the header's
Alert button, the Alerts tab and settings tab, every "Add alert" row, Alt + A, the chart's alert lines and the alert
engine). Every web user is a known hub account, so each switch is turned on once its hub module serves it (community
HUB-6, sync HUB-5, alerts with the hub's live stream HUB-2), without other code changes.

implementations:
  - src/data/alerts-available.ts:webFeature
  - src/data/alerts-available.ts

verifies:
  - src/data/__tests__/web-build.test.ts

**Acceptance**
<!-- id: REQ-WEBB-019.A1 -->
- The web build shows no Community tab, makes no community or sync request, and shows no Alert button, Alerts tab or "Add alert" row; Alt + A does nothing.
<!-- id: REQ-WEBB-019.A2 -->
- Building the web version with only the alerts switch on shows the alerts and still no community or sync.
<!-- id: REQ-WEBB-019.A3 -->
- The desktop build's community, sync and alerts are unchanged by the web build's switches.

<!-- id: REQ-WEBB-020 -->
## The page MUST reach the hub only through the web server, which attaches the user's hub token

The server session is the browser version's only sign-in (owner's decision, 26/12/2026). The user's hub access and
refresh tokens stay in that session on the server (REQ-WEBB-002); the page never receives, stores or sends one. Every
hub call made for the signed-in user goes from the page to the server's `/api`, and the server makes it with that
user's own token: account sync (`/app/v1/sync`), community (`<hub>/community`) and the real-time stream
(`/market/v1/stream/rt`), each once its switch is on (REQ-WEBB-019), and the usage events of a user who opted in
(USEC-DOC, market-data-hub USE-DOC). These calls never use the server's shared hub token (REQ-WEBB-004). A user whose
grant lacks `stream:rt` gets no stream: the page refreshes quotes by polling snapshots, as the desktop app does
(INHUB-DOC). The page's Content-Security-Policy allows no request to the hub's origin.

implementations:
  - src-tauri/crates/server/src/hub_auth.rs:proxy
  - src-tauri/crates/server/src/main.rs:CSP
  - src-tauri/crates/server/src/invoke.rs:set_chart_subscription
  - src-tauri/crates/server/src/hub_stream.rs:stream
  - src-tauri/crates/server/src/hub_auth.rs:PASSED_TO_PAGE

verifies:
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_020_a1_a4_hub_calls_carry_the_users_token_and_stop_with_the_session
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_020_a3_indian_symbols_are_not_streamed_from_the_gateway
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_020_a3_the_stream_needs_stream_rt_after_the_sign_in_gate
  - src-tauri/crates/server/src/hub_auth.rs:relayed_answers_keep_the_etag_the_304_and_the_hubs_clock
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_002_a3_the_cookie_and_no_token_in_any_answer

**Acceptance**
<!-- id: REQ-WEBB-020.A1 -->
- With usage statistics on, a flushed batch leaves the page as one call to the server's `/api`, and the stub hub receives one `POST /v1/app-events` carrying `Authorization: Bearer <that user's access token>`, not the server's hub token.
<!-- id: REQ-WEBB-020.A2 -->
- During a session that uses every switched-on feature, the browser makes no request to the hub's origin, and no response, script-readable cookie, `localStorage`, `sessionStorage` or IndexedDB entry holds a hub access or refresh token.
<!-- id: REQ-WEBB-020.A3 -->
- For a user whose grant lacks `stream:rt`, the server opens no stream to the hub for that user and the page's quotes update by polling; with `stream:rt`, the server opens `/market/v1/stream/rt` with that user's token.
<!-- id: REQ-WEBB-020.A4 -->
- After the session ends (REQ-WEBB-003), the server makes no further hub call with that user's token, and a page call relaying a hub request answers `401`.
<!-- id: REQ-WEBB-020.A5 -->
- A relayed hub answer keeps the hub's `X-Server-Time` and `ETag`, and the page's `If-None-Match` reaches the hub: the India screener state asked again with its ETag answers `304` with no body.

<!-- id: REQ-WEBB-021 -->
## The browser version's symbol search MUST list the hub's Indian listings, closed ones included

Added 27/12/2026 (gap found while taking the hub site's user-guide screenshots): the search of the browser version
goes through the web server's `search_tickers`, which adds the hub's rows to the OpenTrader gateway's as the desktop
app does (REQ-INHUB-005): `GET <hub>/market/v1/tickers?search=<query>&limit=50`, read for the signed-in visitor with
that visitor's hub token (REQ-WEBB-020); the server's own hub token (REQ-WEBB-004) only when the visitor's cannot be
had or its search fails. A closed listing of a reused symbol is its own line with the closed sign and its last
session (REQ-INHUB-010), and charts from the hub's daily bars only, none after that session. When the gateway cannot
answer (no gateway token, or it fails), the hub's rows are the answer: the gateway token matters for US listings only.
The dialog of the browser version asks its server as the desktop app's asks the app (fixed 27/12/2026: it took the
missing Tauri internals for no backend and searched only its static catalogue).

implementations:
  - src-tauri/crates/server/src/invoke.rs:search_tickers
  - src-tauri/crates/server/src/invoke.rs:hub_search
  - src-tauri/crates/server/src/hub_market.rs:search_at
  - src-tauri/crates/server/src/hub_market.rs:hub_query
  - src-tauri/crates/server/src/hub_market.rs:search_rows
  - src-tauri/crates/server/src/hub_market.rs:closed_day
  - src-tauri/crates/server/src/hub_market.rs:bars
  - src-tauri/crates/server/src/hub_market.rs:recent
  - src/window/header/symbol-search/search-model.ts:backendSearch

verifies:
  - src/window/header/symbol-search/__tests__/backend-search.test.ts:asks the server in the browser version, the app in the desktop app, nothing elsewhere
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_021_a1_a2_search_lists_the_hubs_indian_listings_with_the_users_token
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_021_a2_search_needs_no_server_hub_token
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_021_a3_a_closed_listing_charts_its_daily_bars_only
  - src-tauri/crates/server/src/hub_market.rs:closed_listings
  - src-tauri/crates/server/src/hub_market.rs:hub_queries
  - src-tauri/crates/server/src/india_e2e.rs:indian_listings_of_the_browser_version_against_a_running_hub

**Acceptance**
<!-- id: REQ-WEBB-021.A1 -->
- Signed in, with no OpenTrader gateway token on the server, searching `RELI` lists `RELIANCE` on `NSE`, and the hub's `NSE:XYZ~20190315` (`closed` `2019-03-15`) as `XYZ` with the closed sign and 15/03/2019; the hub was asked with the visitor's token, not the server's.
<!-- id: REQ-WEBB-021.A2 -->
- Without the server's hub token configured, `NSE:RELI` still lists `RELIANCE`; `NASDAQ:AAPL` does not ask the hub; no answer holds a hub token.
<!-- id: REQ-WEBB-021.A3 -->
- `NSE:XYZ~20190315` asks the hub for no minute bars, and its daily chart asks `bars/NSE:XYZ~20190315` with `tf=1d` only, none after 15/03/2019.

<!-- id: REQ-WEBB-022 -->
## The browser version MUST show Indian symbols' quotes and live data from the hub, not the gateway

Added 27/12/2026: the web server streams only the gateway's symbols and drops the Indian ones from a tab's
subscriptions (REQ-WEBB-020.A3). The page then reads their live data from the hub itself, through the web server and
with the signed-in user's token, as the desktop app's hub task does (HLS-DOC, REQ-INHUB-004):
- with `stream:rt` granted, one WebSocket to the server's `/hub-stream/rt` (REQ-HLS-001), subscribed to a chart's
  `bar1m`, `trade` and `quote` and a watchlist's (alerts included) `trade` channels; a trade's change is against the
  previous close of the latest snapshot, read once a minute beside the stream;
- without it, after the hub refused it (`NOT_ENTITLED`, `downgraded`, close 4403, until the page is loaded again), or
  while the stream is down: the hub's bulk snapshots (`/hub/market/v1/snapshot?tickers=`) every 5 seconds; when they
  cannot be read, each symbol's snapshot through the server's `get_ticker_snapshot` (REQ-WEBB-004).

The views get the events the desktop backend sends (`trade-tick`, `chart-aggregate`, `chart-quote`, `hub-live-tier`):
the watchlist's Last and Chg%, the chart's header quote and live bar, its Bid and Ask lines (REQ-INHUB-008) and the
title bar's hub tier (REQ-HLS-005). A closed listing has no live data. The OpenTrader gateway token plays no part for
an Indian symbol. Not in the browser version: level 1 (the Scalping Desk is desktop only). The Stock Screener's India
market `hub:IN` is REQ-WEBB-023. An Indian symbol's reference info (`get_ticker_info`, the Details panel) carries the
hub's sector, industry, ISIN, shares outstanding and (owner's token) market cap, as the desktop app's does (found
27/12/2026 against real hub data: the server dropped them and the panel showed "—").

implementations:
  - src-tauri/crates/server/src/hub_market.rs:shape_info
  - src/web/hub-live.ts:noteSubscription
  - src/web/hub-live.ts:takeSnapshot
  - src/web/hub-live.ts:channelsOf
  - src/web/hub-live.ts:isHubLive
  - src/web/tauri-core.ts:invoke
  - src/data/hub/live.ts:initHubTier

verifies:
  - src/web/__tests__/hub-live.test.ts:polls the hub's snapshots with no gateway token: the watchlist's Last and Chg% of an Indian symbol
  - src/web/__tests__/hub-live.test.ts:gives a charted Indian symbol its header quote, live minute bar and Bid / Ask
  - src/web/__tests__/hub-live.test.ts:with stream:rt, streams through the server's /hub-stream/rt, a trade's change against the previous close
  - src/web/__tests__/hub-live.test.ts:drops to polling for good when the hub downgrades the session
  - src/web/__tests__/hub-live.test.ts:reads each symbol's snapshot through the server when the bulk snapshots cannot be read
  - src/web/__tests__/hub-live.test.ts:knows which symbols have live data from the hub
  - src-tauri/crates/server/src/hub_market.rs:req_webb_022_a5_ticker_info_keeps_the_hubs_reference_fields

**Acceptance**
<!-- id: REQ-WEBB-022.A1 -->
- A user without `stream:rt` and a watchlist of `NASDAQ:AAPL`, `NSE:RELIANCE` and `NSE:XYZ~20190315`: the page asks `/hub/market/v1/snapshot?tickers=NSE:RELIANCE` (only), every 5 seconds, and the watchlist shows RELIANCE's Last 2950 and its change; no stream opens. When that route fails, `get_ticker_snapshot` of `NSE:RELIANCE` gives the same row.
<!-- id: REQ-WEBB-022.A2 -->
- A chart on `NSE:RELIANCE` gets its quote, the snapshot's minute bar and its Bid 2949.5 / Ask 2950.5; once the pane shows `NASDAQ:AAPL`, no more snapshots are asked.
<!-- id: REQ-WEBB-022.A3 -->
- With `stream:rt`, the page opens `wss://<app>/hub-stream/rt` and subscribes `bar1m`, `trade` and `quote` of `NSE:RELIANCE` (charted) and `trade:NSE:TCS` (listed), sending no `auth`; the badge goes from connecting to Real-time; a trade at 2961.4 with a previous close of 2940 shows a change of 21.4; snapshots are then asked once a minute.
<!-- id: REQ-WEBB-022.A4 -->
- After `{"type":"status","status":"downgraded"}`, the page polls every 5 seconds, opens no new stream and shows the polled tier.
<!-- id: REQ-WEBB-022.A5 -->
- `get_ticker_info` of `NSE:RELIANCE` gives the hub's sector, industry and ISIN `INE002A01018`; a blank sector or industry is none, not an empty pill.

<!-- id: REQ-WEBB-023 -->
## The browser version's Stock Screener MUST offer the hub's India market `hub:IN`

Added 27/12/2026: the desktop app's India market of the hub (REQ-INHUB-012..014) through the web server. The server
answers the `plugin_screener_*` commands for `hub:IN` alone (the browser version has no data plugins; any other key is
refused as no plugin serves it):
- `plugin_screener_markets` lists `hub:IN` ("Market data hub", `IN`) to a visitor the hub serves: the signed-in
  visitor with that visitor's hub token, else the server's own hub token (REQ-WEBB-004); nobody when neither is had, or
  once the hub answered the visitor's token 403 `market_not_allowed`.
- The India state (`GET <hub>/v1/screener/india/state`) is read for each hub account apart (a non-owner's state has no
  `f.` fundamentals, REQ-INHUB-012.A3), when a panel opens or scans it and the copy held is older than 15 minutes, with
  the copy's `ETag` as `If-None-Match`: a 304 keeps the copy, 403 `market_not_allowed` stops the reads of that account,
  503 `not_ready` is asked again after its `Retry-After` (REQ-INHUB-013, read on use rather than in the background).
  A scan arriving during a read waits for the copy that read writes. Without a copy, a scan kept to a few `tickers`
  (the watchlist's metric columns, REQ-INHUB-014) reads those rows alone (`?tickers=`).
- The table, fields and filters are the desktop app's (core `screener::india`): the state's columns, a field offered
  only when the state holds its key, the session on the hub's NSE calendar (read once a day).
- The rows a tab's panels show (`plugin_screener_visible`, at most 200, owners kept per tab as the server's own
  screener's) are live: while the tab holds a panel on `hub:IN` the server reads the hub's bulk snapshots of those rows
  only (requests of at most 100) every 10 s with the tab's token, and tells that tab alone (`plugin-screener-update`)
  when they changed. The browser version does not stream the screener's rows (the hub's live task is the desktop app's);
  its rows off screen show the state's last bar. Closing the last panel, or the tab's event socket closing, stops the
  reads.
- Hub tokens stay on the server: no answer holds one.

implementations:
  - src-tauri/crates/server/src/hub_screener.rs:who
  - src-tauri/crates/server/src/hub_screener.rs:HubScreener.check
  - src-tauri/crates/server/src/hub_screener.rs:HubScreener.table
  - src-tauri/crates/server/src/hub_screener.rs:poll
  - src-tauri/crates/server/src/invoke.rs:plugin_screener_markets
  - src-tauri/crates/server/src/invoke.rs:plugin_screener_open
  - src-tauri/crates/server/src/invoke.rs:plugin_screener_scan
  - src-tauri/crates/server/src/invoke.rs:plugin_screener_visible
  - src-tauri/crates/server/src/hub_market.rs:screener_live
  - src-tauri/crates/server/src/hub_market.rs:nse_holidays
  - src-tauri/crates/core/src/screener/india.rs:catalog
  - src/data/watchlist-metrics.ts:readMarkets

verifies:
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_023_a1_the_hubs_india_market_with_the_users_token
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_023_a2_the_state_is_kept_by_its_etag_and_refusals_stop_it
  - src-tauri/crates/server/src/webb_tests.rs:req_webb_023_a3_the_shown_rows_are_live
  - src-tauri/crates/server/src/hub_screener.rs:shown_rows_are_capped_and_polled_rows_replace_theirs
  - src/data/__tests__/watchlist-metrics-hub.test.ts:reads the hub's India market without the plugins' status (the browser version)

**Acceptance**
<!-- id: REQ-WEBB-023.A1 -->
- Signed in, `plugin_screener_markets` lists `hub:IN`; a scan of `hub:IN` lists `NSE:RELIANCE` with its RSI from the state read with the visitor's token, the fields offer RSI and not a field the state lacks; signed out with no server hub token, no market is listed; no answer holds a hub token.
<!-- id: REQ-WEBB-023.A2 -->
- Two panels opening within 15 minutes cause one state read; a read after that sends the ETag and a 304 keeps the rows; a 403 `market_not_allowed` drops `hub:IN` from the markets of that account.
<!-- id: REQ-WEBB-023.A3 -->
- With `NSE:RELIANCE` shown, the server asks `/market/v1/snapshot?tickers=NSE:RELIANCE` with the visitor's token, the tab gets `plugin-screener-update` for `hub:IN`, and the next scan shows the snapshot's price; a row not shown keeps the state's last bar; after the panel closes no snapshot is asked.
