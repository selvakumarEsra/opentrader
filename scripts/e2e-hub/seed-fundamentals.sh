#!/usr/bin/env bash
# Copies a few real companies' fundamentals into the e2e hub stack, for the company page's checks
# (specs/fundamentals-view.md REQ-FUND-VIEW-014.A5). Run by run.sh after the stack is up and seeded.
#
# The source is the owner's own hub ClickHouse, read only (SELECT): E2E_FUNDAMENTALS_SOURCE names its Docker container
# (default market-data-clickhouse-1). The rows are licensed for the owner's personal use: they are copied into the
# throwaway stack only, never into this repository. Without the source the copy is skipped (exit 3) and run.sh skips
# the fundamentals checks with a note.
#
#   seed-fundamentals.sh <stack ClickHouse http> <stack Postgres DSN>
#
# For each company: its NSE and BSE listings in the stack's security master (Postgres) and instruments (ClickHouse),
# then its fundamentals_company and fundamentals_financials rows under the stack's listing id.
set -euo pipefail
CH=$1 PG_DSN=$2
SRC=${E2E_FUNDAMENTALS_SOURCE:-market-data-clickhouse-1}
PSQL=${PG_BIN:-/Library/PostgreSQL/18/bin}/psql
# symbol, NSE token, BSE token (Dhan security ids as the stack's instruments hold them); ids in the stack from 101
COMPANIES=${E2E_FUNDAMENTALS_COMPANIES:-ABB ADANIPORTS APOLLOHOSP}
log() { echo "seed-fundamentals: $*"; }
src() { docker exec "$SRC" clickhouse-client --readonly 1 -q "$1"; }
q() { curl -sfS "$CH/" --data-binary "$1"; }

docker inspect "$SRC" >/dev/null 2>&1 && src "SELECT 1" >/dev/null 2>&1 || { log "no source ClickHouse ($SRC): skipped"; exit 3; }

n=100
for sym in $COMPANIES; do
  n=$((n + 1))
  # the owner's listing of the company and its two exchanges' instruments
  lid=$(src "SELECT any(listing_id) FROM market_data_hub.fundamentals_company FINAL
             WHERE dictGet('market_data_hub.listing_info', 'symbol', listing_id) = '$sym'
               AND dictGet('market_data_hub.listing_info', 'exchange_mic', listing_id) = 'XNSE'")
  [[ -n $lid && $lid != 0 ]] || { log "$sym: no fundamentals in the source: skipped"; continue; }
  read -r nse_tok nse_name < <(src "SELECT instrument_token, name FROM ohlcv_in.instruments_latest WHERE exchange = 'NSE' AND tradingsymbol = '$sym' LIMIT 1 FORMAT TSV")
  read -r bse_tok bse_code < <(src "SELECT instrument_token, exchange_token FROM ohlcv_in.instruments_latest WHERE exchange = 'BSE' AND tradingsymbol = '$sym' LIMIT 1 FORMAT TSV" || true)
  name=$(src "SELECT any(company_name) FROM market_data_hub.fundamentals_company FINAL WHERE listing_id = $lid")
  nse_lid=$((1000 + n)) bse_lid=$((2000 + n))
  "$PSQL" -q -v ON_ERROR_STOP=1 "$PG_DSN" <<SQL
INSERT INTO issuer (issuer_id, legal_name, country) VALUES ($n, '${name//\'/\'\'}', 'IN') ON CONFLICT DO NOTHING;
INSERT INTO instrument (instrument_id, issuer_id, asset_class, currency, isin) VALUES ($n, $n, 'equity', 'INR', NULL) ON CONFLICT DO NOTHING;
INSERT INTO listing (listing_id, instrument_id, exchange_mic, symbol, is_primary, currency, listed_on, delisted_on, board, sector) VALUES
  ($nse_lid, $n, 'XNSE', '$sym', true, 'INR', '2000-01-03', NULL, 'main', NULL) ON CONFLICT DO NOTHING;
INSERT INTO identifier_map (id_type, id_value, valid_from, valid_to, entity_kind, entity_id, source) VALUES
  ('broker_token', 'dhan:$nse_tok', '2000-01-01', NULL, 'listing', $nse_lid, 'e2e') ON CONFLICT DO NOTHING;
SQL
  q "INSERT INTO ohlcv_in.instruments (snapshot_date, instrument_token, exchange_token, tradingsymbol, name, exchange, segment,
       instrument_type, expiry, strike, tick_size, lot_size, last_price, ingested_at) VALUES
     (today(), $nse_tok, $nse_tok, '$sym', '${nse_name//\'/\'\'}', 'NSE', 'NSE', 'EQ', NULL, 0, 0.05, 1, 0, now64())"
  if [[ -n ${bse_tok:-} ]]; then
    "$PSQL" -q -v ON_ERROR_STOP=1 "$PG_DSN" <<SQL
INSERT INTO listing (listing_id, instrument_id, exchange_mic, symbol, is_primary, currency, listed_on, delisted_on, board, sector) VALUES
  ($bse_lid, $n, 'XBOM', '$bse_code', false, 'INR', '2000-01-03', NULL, 'main', NULL) ON CONFLICT DO NOTHING;
INSERT INTO identifier_map (id_type, id_value, valid_from, valid_to, entity_kind, entity_id, source) VALUES
  ('broker_token', 'dhan:$bse_tok', '2000-01-01', NULL, 'listing', $bse_lid, 'e2e') ON CONFLICT DO NOTHING;
SQL
    q "INSERT INTO ohlcv_in.instruments (snapshot_date, instrument_token, exchange_token, tradingsymbol, name, exchange, segment,
         instrument_type, expiry, strike, tick_size, lot_size, last_price, ingested_at) VALUES
       (today(), $bse_tok, $bse_code, '$sym', '${nse_name//\'/\'\'}', 'BSE', 'BSE', 'EQ', NULL, 0, 0.05, 1, 0, now64())"
  fi
  # the rows themselves, under the stack's NSE listing id (TSV through: read in the source, written in the stack)
  src "SELECT $nse_lid, basis, company_name, face_value, current_price, market_cap, as_of FROM market_data_hub.fundamentals_company FINAL WHERE listing_id = $lid FORMAT TSV" \
    | curl -sfS "$CH/?query=$(printf %s 'INSERT INTO market_data_hub.fundamentals_company (listing_id, basis, company_name, face_value, current_price, market_cap, as_of) FORMAT TSV' | jq -sRr @uri)" --data-binary @-
  src "SELECT $nse_lid, basis, statement, item, period_end, value, unit, as_of FROM market_data_hub.fundamentals_financials FINAL WHERE listing_id = $lid FORMAT TSV" \
    | curl -sfS "$CH/?query=$(printf %s 'INSERT INTO market_data_hub.fundamentals_financials (listing_id, basis, statement, item, period_end, value, unit, as_of) FORMAT TSV' | jq -sRr @uri)" --data-binary @-
  log "$sym: NSE:$sym (listing $nse_lid)$([[ -n ${bse_tok:-} ]] && echo " and BSE:$bse_code") ← $(q "SELECT count() FROM market_data_hub.fundamentals_financials WHERE listing_id = $nse_lid") values"
done
q "SYSTEM RELOAD DICTIONARIES" >/dev/null || true
