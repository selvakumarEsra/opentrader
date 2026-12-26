---
id: INDIA-DOC
title: Indian market data plugins (Zerodha Kite Connect, Dhan)
owner: selvakumarEsra
priority: high
---

<!-- id: INDIA-DOC -->
# Indian market data plugins (Zerodha Kite Connect, Dhan)

Two data plugins, `zerodha` and `dhan`, serve Indian stocks, indices, futures
and options from the user's own Kite Connect app or Dhan account: the
instrument list (static data), history bars kept in the plugins' bar store
(the moomoo plugin's store, shared through `plugins/kit`: SQLite by default,
ClickHouse when set), and live prices streamed over the broker's WebSocket.
Symbols are `<exchange>:<trading symbol>` with the exchanges `NSE`, `BSE`
(cash and indices), `NFO`, `BFO` (equity derivatives), `MCX` (commodities) and
`CDS` (currency); spaces in a trading symbol become `_` (`NSE:NIFTY_50`). Both
plugins serve the same exchanges: enabling one turns the other off (specs/default-plugins.md
REQ-DEFPLUG-004). Dhan is a default plugin, installed and turned on by itself once its login is found.

<!-- id: REQ-INDIA-001 -->
## Each plugin MUST log in from the credentials in its settings, without a browser

Zerodha: `KITE_API_KEY`, `KITE_API_SECRET`, `KITE_USER_ID`, `KITE_PASSWORD`,
`KITE_TOTP_SECRET` (the settings `apiKey`, `apiSecret`, `userId`, `password`,
`totpSecret`). The plugin logs in to Kite with the user id, the password and a
TOTP code made from the secret, takes the Kite Connect `request_token` and
exchanges it (with the API secret's checksum) for the day's `access_token`.
Dhan: `DHAN_CLIENT_ID`, `DHAN_PIN`, `DHAN_TOTP_SECRET` make the day's access
token through Dhan's TOTP token endpoint; or `DHAN_ACCESS_TOKEN` is used as
given. The token is kept in the plugin's folder (readable by the user only)
and made again when it expires or the broker refuses it. Secrets are `secret`
settings (masked in Settings > Plugins) and never written to the log.

implementations:
  - plugins/kit/src/totp.rs:code
  - plugins/zerodha/src/auth.rs:login
  - plugins/dhan/src/auth.rs:generate

verifies:
  - plugins/kit/src/totp.rs:rfc_6238_vectors
  - plugins/kit/src/totp.rs:secrets_are_read_loosely_and_bad_ones_refused
  - plugins/zerodha/src/auth.rs:the_session_checksum_is_sha256_of_key_token_secret
  - plugins/zerodha/src/auth.rs:missing_credentials_are_named
  - plugins/dhan/src/auth.rs:missing_credentials_are_named
  - plugins/kit/src/token.rs:a_private_file_is_the_users_only
  - plugins/kit/src/token.rs:a_refused_login_answers_its_refusal_until_the_credentials_change

## Acceptance
<!-- id: REQ-INDIA-001.A1 -->
- The TOTP code of the RFC 6238 test secret at 59 s is `287082` (SHA-1, 6 digits, 30 s).
<!-- id: REQ-INDIA-001.A2 -->
- The Kite session checksum is the SHA-256 hex of api_key + request_token + api_secret.
<!-- id: REQ-INDIA-001.A3 -->
- Missing credentials are named in the error the app shows (e.g. "Set KITE_API_KEY in Settings > Plugins"), and a refused login is not retried more than once a minute.
<!-- id: REQ-INDIA-001.A4 -->
- Settings of type `secret` are accepted by the app's manifest check and shown as password fields.

<!-- id: REQ-INDIA-002 -->
## Each plugin MUST serve the broker's whole instrument list for search and symbol info

The list (Kite: the instruments dump; Dhan: the scrip master) is loaded at the
first connection and kept on disk, loaded again once a day. Search ranks exact
trading symbol, then prefix, then every query word found in the symbol or the
name (so `NIFTY 24000 CE` finds that strike's options), cash and indices before
derivatives, nearer expiries first; at most 50 rows. Types: `stock`, `index`,
`fund` (ETFs), `futures` (futures and options). Symbol info gives the name,
INR, Asia/Kolkata, the exchange's session (NSE/BSE/NFO/BFO 0915-1530, MCX
0900-2330, CDS 0900-1700), the price scale of the tick size and the intervals.

implementations:
  - plugins/kit/src/catalog.rs:Catalog
  - plugins/zerodha/src/instruments.rs:parse
  - plugins/dhan/src/instruments.rs:parse

verifies:
  - plugins/zerodha/src/instruments.rs:rows_become_the_apps_symbols
  - plugins/zerodha/src/instruments.rs:a_gzipped_dump_is_read
  - plugins/dhan/src/instruments.rs:rows_become_the_apps_symbols
  - plugins/dhan/src/instruments.rs:weekly_options_differ_by_their_expiry_date
  - plugins/kit/src/catalog.rs:exact_symbol_first_then_cash_before_derivatives
  - plugins/kit/src/catalog.rs:found_by_symbol_and_key_and_kept_on_disk

## Acceptance
<!-- id: REQ-INDIA-002.A1 -->
- A Kite dump row `NSE,RELIANCE,EQ` becomes `NSE:RELIANCE` (stock) and an `NFO-OPT` row `NIFTY25NOV24000CE` becomes `NFO:NIFTY25NOV24000CE` (futures) with its token, lot size and expiry.
<!-- id: REQ-INDIA-002.A2 -->
- A Dhan row of `NSE_EQ` RELIANCE (`E`, `EQUITY`) becomes `NSE:RELIANCE`; an `OPTIDX` row of segment `D` on NSE becomes an `NFO:` symbol; an `INDEX` row becomes an `index`.
<!-- id: REQ-INDIA-002.A3 -->
- Searching `nifty 24000 ce` returns that strike's options before others; searching `RELIANCE` returns `NSE:RELIANCE` first.

<!-- id: REQ-INDIA-003 -->
## History bars MUST come from the bar store, asking the broker only for the missing trading time

`data.bars` answers from the store when it covers the window; only gaps that
can hold trading time (weekdays within the exchange's session) are asked of
the broker, in the broker's largest allowed steps (Kite: minute 60 days,
3-10 minute 100, 15-30 minute 200, 60 minute 400, day 2000; Dhan: intraday 90
days within the last five years, day in 10-year steps), paced to the broker's
rate limits (Kite 3/s, Dhan 4/s). What was asked is marked covered up to the
start of the forming bar. A refused request answers the stored bars when there
are any. Served intervals: Kite `1, 3, 5, 10, 15, 30, 60, 1D`; Dhan `1, 5, 15, 60, 1D`.

implementations:
  - plugins/kit/src/history.rs:History
  - plugins/zerodha/src/history.rs
  - plugins/dhan/src/history.rs

verifies:
  - plugins/kit/src/history.rs:a_covered_window_needs_no_broker
  - plugins/kit/src/history.rs:a_weekend_gap_is_not_asked
  - plugins/kit/src/history.rs:a_long_window_is_asked_in_the_brokers_steps_newest_first
  - plugins/kit/src/history.rs:the_forming_bar_stays_uncovered_and_a_refusal_answers_the_store
  - plugins/zerodha/src/history.rs:candles_are_stamped_at_their_start
  - plugins/dhan/src/history.rs:arrays_become_bars

## Acceptance
<!-- id: REQ-INDIA-003.A1 -->
- A covered window is answered without asking the broker; a weekend gap is not asked.
<!-- id: REQ-INDIA-003.A2 -->
- A 1-minute window of 150 days is asked in three Kite steps (60, 60, 30 days).
<!-- id: REQ-INDIA-003.A3 -->
- Kite candles (`2024-11-14T09:15:00+0530`) and Dhan candles (epoch arrays) become bars stamped at their start in UNIX seconds; a daily bar starts at its day's midnight in Asia/Kolkata.

<!-- id: REQ-INDIA-004 -->
## Live prices MUST stream from the broker's WebSocket and fill the store's 1-minute bars

`data.subscribe` (and the "Always record" symbols) are subscribed on the
broker's WebSocket (Kite `full` mode, Dhan quote packets), again after each
reconnect. Each tick becomes a `data.quote` (price, previous close, the forming
minute and day). Ticks build 1-minute bars; each minute seen from its start is
written to the store's 1-minute series and marked covered, so in market hours
charts read the stream and outside them the store.

implementations:
  - plugins/kit/src/live.rs:Minutes
  - plugins/zerodha/src/ticker.rs:parse
  - plugins/dhan/src/feed.rs:parse

verifies:
  - plugins/kit/src/live.rs:the_minute_seen_from_its_start_is_written_not_the_one_joined
  - plugins/kit/src/live.rs:a_new_days_first_minute_counts_from_none
  - plugins/kit/src/live.rs:a_reconnect_drops_the_minute_in_progress
  - plugins/zerodha/src/ticker.rs:a_packet_becomes_a_tick
  - plugins/dhan/src/feed.rs:quote_and_prev_close_packets_read_back
  - plugins/dhan/src/feed.rs:subscriptions_go_100_at_a_time

## Acceptance
<!-- id: REQ-INDIA-004.A1 -->
- A Kite `full` packet (184 bytes, big-endian, paise) and an index packet (32 bytes) read back their price, day open/high/low/close, volume and exchange time.
<!-- id: REQ-INDIA-004.A2 -->
- A Dhan quote packet (code 4, little-endian float32) and prev-close packet (code 6) read back price, day values, volume and the previous close.
<!-- id: REQ-INDIA-004.A3 -->
- Ticks over three minutes write the second minute (seen from its start) and not the first (joined midway); its volume is the change of the day's volume.

<!-- id: REQ-INDIA-005 -->
## A broker stream that goes silent MUST be dropped and connected again

Kite sends a heartbeat every second and Dhan pings every 10 s, market open or
not, so a stream that sends nothing for 30 s is dead even when the operating
system still holds its connection open (the computer slept, or moved to
another network). The plugin then closes it and connects again as after any
drop: with a token made again if the broker refuses the old one, and the
wanted symbols subscribed again. Live prices resume within about a minute of
the network coming back, without restarting the plugin or the app.

implementations:
  - plugins/kit/src/socket.rs:run

verifies:
  - plugins/kit/src/socket.rs:a_silent_connection_is_dropped
  - plugins/kit/src/socket.rs:heartbeats_keep_a_connection

## Acceptance
<!-- id: REQ-INDIA-005.A1 -->
- A connection that receives nothing for 30 s ends as dropped, and the stream connects again.
<!-- id: REQ-INDIA-005.A2 -->
- A connection receiving only heartbeats or pings stays connected.

<!-- id: REQ-INDIA-006 -->
## Each plugin MUST serve the screener's India market

Both plugins answer `data.screen` for the market `IN` (specs/screener-plugin-markets.md) with the same rows: every NSE
and BSE cash listing and index of their instrument list, priced by the broker's quote call in batches within its rate
limit (Zerodha: `GET /quote`, 500 instruments; Dhan: `POST /v2/marketfeed/quote`, 1,000 instruments, one call a
second), with the technical columns from the bar store (plugins/kit screen.rs). Whichever of the two is enabled
serves India.

implementations:
  - plugins/dhan/src/screen.rs:member
  - plugins/dhan/src/screen.rs:quote_body
  - plugins/dhan/src/screen.rs:quotes
  - plugins/zerodha/src/screen.rs:member

verifies:
  - plugins/dhan/src/screen.rs:members_are_cash_listings_and_indices
  - plugins/dhan/src/screen.rs:the_quote_body_groups_by_segment
  - plugins/dhan/src/screen.rs:quotes_read_dhans_answer

## Acceptance
<!-- id: REQ-INDIA-006.A1 -->
- Dhan's quote answer for `NSE_EQ` 2885 with `last_price` 1228.8 and `ohlc.close` 1235 gives `NSE:RELIANCE` price 1228.8 and previous close 1235.
<!-- id: REQ-INDIA-006.A2 -->
- 2,500 instruments are asked in 3 calls of at most 1,000, grouped by Dhan segment (`NSE_EQ`, `BSE_EQ`, `IDX_I`).
<!-- id: REQ-INDIA-006.A3 -->
- A refused or failed quote call leaves the rows without a live price and the answer carries the error (the app then prices them from the hub, REQ-SCREEN-MKT-011).

