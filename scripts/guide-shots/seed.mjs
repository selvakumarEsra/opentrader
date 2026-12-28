#!/usr/bin/env node
/*
 * Seeds the hub's e2e stack (market-data-hub deploy/tests/e2e/stack.sh, native mode) with NSE bars for the guide's
 * screenshots: about two years of daily bars, six months of hourly and 15-minute, a month of 5-minute and the last sessions of
 * 1-minute bars for a set of liquid NSE listings and the NIFTY 50 index.
 *
 * The bars are real, historical and delayed (specs/public-site.md in the hub, REQ-SITE-002.A4) when a source hub is
 * given: GUIDE_SOURCE_URL (a hub's public origin, e.g. https://hub.example) and GUIDE_SOURCE_TOKEN (an mdh_live_ token
 * with rest:read for IN). Without them every series is a synthetic random walk, clearly not a real price.
 *
 *   node seed.mjs        env: GUIDE_CH (http://127.0.0.1:25123), GUIDE_PG_DSN, PG_BIN, GUIDE_TO (last day, YYYY-MM-DD)
 */
import { execFileSync } from "node:child_process";

const env = (k, d) => process.env[k] ?? d;
const CH = env("GUIDE_CH", "http://127.0.0.1:25123");
const PG_DSN = env("GUIDE_PG_DSN", "postgres://mdh:mdh@127.0.0.1:25432/mdh?sslmode=disable");
const PSQL = `${env("PG_BIN", "/Library/PostgreSQL/18/bin")}/psql`;
const SRC = env("GUIDE_SOURCE_URL", "");
const SRC_TOKEN = env("GUIDE_SOURCE_TOKEN", "");
const istDay = (ms) => new Date(ms + 5.5 * 3600e3).toISOString().slice(0, 10);
const TO = env("GUIDE_TO", istDay(Date.now() - 86400e3));
const addDays = (d, n) => istDay(Date.parse(`${d}T00:00:00+05:30`) + n * 86400e3);

// listing id, issuer, ISIN, symbol, name, sector, Dhan security id; the first three and the index exist in the e2e seed
const LISTINGS = [
  [1, 1, "INE002A01018", "RELIANCE", "Reliance Industries Ltd", "Oil Gas & Consumable Fuels", 2885],
  [3, 2, "INE009A01021", "INFY", "Infosys Ltd", "Information Technology", 1594],
  [4, null, null, "NIFTY 50", "NIFTY 50", null, 13],
  [11, 11, "INE467B01029", "TCS", "Tata Consultancy Services Ltd", "Information Technology", 11536],
  [12, 12, "INE040A01034", "HDFCBANK", "HDFC Bank Ltd", "Financial Services", 1333],
  [13, 13, "INE090A01021", "ICICIBANK", "ICICI Bank Ltd", "Financial Services", 4963],
  [14, 14, "INE062A01020", "SBIN", "State Bank of India", "Financial Services", 3045],
  [15, 15, "INE397D01024", "BHARTIARTL", "Bharti Airtel Ltd", "Telecommunication", 10604],
  [16, 16, "INE154A01025", "ITC", "ITC Ltd", "Fast Moving Consumer Goods", 1660],
  [17, 17, "INE018A01030", "LT", "Larsen & Toubro Ltd", "Construction", 11483],
  [18, 18, "INE081A01020", "TATASTEEL", "Tata Steel Ltd", "Metals & Mining", 3499],
  [19, 19, "INE030A01027", "HINDUNILVR", "Hindustan Unilever Ltd", "Fast Moving Consumer Goods", 1394],
  [20, 20, "INE238A01034", "AXISBANK", "Axis Bank Ltd", "Financial Services", 5900],
  [21, 21, "INE237A01028", "KOTAKBANK", "Kotak Mahindra Bank Ltd", "Financial Services", 1922],
  [22, 22, "INE585B01010", "MARUTI", "Maruti Suzuki India Ltd", "Automobile and Auto Components", 10999],
  [23, 23, "INE044A01036", "SUNPHARMA", "Sun Pharmaceutical Industries Ltd", "Healthcare", 3351],
  [24, 24, "INE296A01032", "BAJFINANCE", "Bajaj Finance Ltd", "Financial Services", 317],
  [25, 25, "INE075A01022", "WIPRO", "Wipro Ltd", "Information Technology", 3787],
  [26, 26, "INE213A01029", "ONGC", "Oil & Natural Gas Corporation Ltd", "Oil Gas & Consumable Fuels", 2475],
  [27, 27, "INE733E01010", "NTPC", "NTPC Ltd", "Power", 11630],
];
// the source hub names the index NSE:NIFTY
const srcTicker = (sym) => `NSE:${sym === "NIFTY 50" ? "NIFTY" : sym}`;
// intraday depth per listing: [interval stored, source tf, days back]
const INTRADAY = [
  ["60minute", "1h", 183],
  ["15minute", "15m", 183],
  ["5minute", "5m", 31],
  ["minute", "1m", 7],
];
const INTRADAY_SYMBOLS = new Set(["RELIANCE", "INFY", "TCS", "HDFCBANK", "ICICIBANK", "SBIN", "NIFTY 50"]);

async function ch(q, body) {
  const r = await fetch(`${CH}/?query=${encodeURIComponent(q)}`, { method: "POST", body });
  const t = await r.text();
  if (!r.ok) throw new Error(`ClickHouse: ${t.slice(0, 400)}`);
  return t;
}
function psql(sql) {
  execFileSync(PSQL, ["-q", "-v", "ON_ERROR_STOP=1", PG_DSN], { input: sql, stdio: ["pipe", "inherit", "inherit"] });
}
const sq = (s) => (s === null ? "NULL" : `'${String(s).replace(/'/g, "''")}'`);

async function fetchBars(sym, tf, from, to) {
  const out = { t: [], o: [], h: [], l: [], c: [], v: [] };
  // the source answers at most a bounded number of bars per call: walk the range in slices
  const step = tf === "1m" ? 3 : tf === "5m" ? 15 : tf === "15m" ? 40 : tf === "1h" ? 90 : 800;
  for (let a = from; a <= to; a = addDays(a, step)) {
    const b = [addDays(a, step - 1), to].sort()[0];
    const u = `${SRC}/market/v1/bars/${encodeURIComponent(srcTicker(sym))}?tf=${tf}&from=${a}&to=${b}&adjusted=true`;
    const r = await fetch(u, { headers: { authorization: `Bearer ${SRC_TOKEN}` } });
    if (!r.ok) throw new Error(`${srcTicker(sym)} ${tf}: ${r.status} ${(await r.text()).slice(0, 200)}`);
    const d = await r.json();
    for (const k of Object.keys(out)) out[k].push(...(d[k] ?? []));
  }
  return out;
}

// a seeded random walk in market hours, for a run without a source hub
function synthetic(sym, interval, from, to) {
  let seed = [...sym + interval].reduce((a, c) => (a * 31 + c.charCodeAt(0)) >>> 0, 7);
  const rnd = () => ((seed = (seed * 1664525 + 1013904223) >>> 0) / 2 ** 32);
  const out = { t: [], o: [], h: [], l: [], c: [], v: [] };
  let px = 500 + (seed % 3000);
  const mins = interval === "day" ? 0 : parseInt(interval, 10) || 1;
  for (let d = from; d <= to; d = addDays(d, 1)) {
    const wd = new Date(`${d}T12:00:00Z`).getUTCDay();
    if (wd === 0 || wd === 6) continue;
    const base = Date.parse(`${d}T00:00:00+05:30`);
    const slots = mins ? Math.ceil(375 / mins) : 1;
    for (let i = 0; i < slots; i++) {
      const vol = mins ? 0.002 * Math.sqrt(mins) : 0.015;
      const o = px;
      const c = +(o * (1 + (rnd() - 0.49) * 2 * vol)).toFixed(2);
      out.t.push(mins ? base + (555 + i * mins) * 60e3 : base);
      out.o.push(o);
      out.c.push(c);
      out.h.push(+(Math.max(o, c) * (1 + rnd() * vol * 0.5)).toFixed(2));
      out.l.push(+(Math.min(o, c) * (1 - rnd() * vol * 0.5)).toFixed(2));
      out.v.push(Math.round((mins ? 2000 * mins : 4e6) * (0.5 + rnd())));
      px = c;
    }
  }
  return out;
}

async function main() {
  const real = Boolean(SRC && SRC_TOKEN);
  console.log(`guide-shots seed: ${real ? `real bars from ${SRC}` : "synthetic bars (no GUIDE_SOURCE_URL/TOKEN)"} up to ${TO}`);
  // the security master: the listings the e2e seed lacks
  const fresh = LISTINGS.filter(([lid]) => lid > 10);
  psql(`
INSERT INTO issuer (issuer_id, legal_name, country) VALUES ${fresh.map(([, iss, , , name]) => `(${iss}, ${sq(name)}, 'IN')`).join(", ")} ON CONFLICT DO NOTHING;
INSERT INTO instrument (instrument_id, issuer_id, asset_class, currency, isin) VALUES ${fresh.map(([lid, iss, isin]) => `(${lid}, ${iss}, 'equity', 'INR', ${sq(isin)})`).join(", ")} ON CONFLICT DO NOTHING;
INSERT INTO listing (listing_id, instrument_id, exchange_mic, symbol, is_primary, currency, listed_on, delisted_on, board, sector) VALUES ${fresh.map(([lid, , , sym, , sector]) => `(${lid}, ${lid}, 'XNSE', ${sq(sym)}, true, 'INR', '2000-01-03', NULL, 'main', ${sq(sector)})`).join(", ")} ON CONFLICT DO NOTHING;
INSERT INTO identifier_map (id_type, id_value, valid_from, valid_to, entity_kind, entity_id, source) VALUES ${fresh.map(([lid, , , , , , tok]) => `('broker_token', 'dhan:${tok}', '2020-01-01', NULL, 'listing', ${lid}, 'guide')`).join(", ")} ON CONFLICT DO NOTHING;
INSERT INTO index_membership (index_code, member_instrument_id, valid_from) VALUES ${fresh.map(([lid]) => `('NIFTY50', ${lid}, '2020-01-01')`).join(", ")} ON CONFLICT DO NOTHING;
`);
  const today = istDay(Date.now());
  const inst = fresh.map(([, , , sym, name, , tok]) => ({
    snapshot_date: today, instrument_token: tok, exchange_token: tok, tradingsymbol: sym, name: name.toUpperCase(), exchange: "NSE", segment: "NSE",
    instrument_type: "EQ", expiry: null, strike: 0, tick_size: 0.05, lot_size: 1, last_price: 0, ingested_at: Math.floor(Date.now() / 1000),
  }));
  await ch("INSERT INTO ohlcv_in.instruments FORMAT JSONEachRow", inst.map((r) => JSON.stringify(r)).join("\n"));

  // the e2e seed's straight-line bars and placeholder quotes go first
  const toks = LISTINGS.map((l) => l[6]);
  await ch(`ALTER TABLE ohlcv_in.candles DELETE WHERE instrument_token IN (${[...toks, 500325].join(",")}) SETTINGS mutations_sync = 2`);
  await ch(`ALTER TABLE ohlcv_in.quotes_latest DELETE WHERE instrument_token IN (${toks.join(",")}) SETTINGS mutations_sync = 2`);

  const lastClose = {};
  for (const [, , , sym, , , tok] of LISTINGS) {
    const jobs = [["day", "1d", addDays(TO, -730)]];
    if (INTRADAY_SYMBOLS.has(sym)) for (const [iv, tf, back] of INTRADAY) jobs.push([iv, tf, addDays(TO, -back)]);
    const counts = [];
    for (const [iv, tf, from] of jobs) {
      const b = real ? await fetchBars(sym, tf, from, TO) : synthetic(sym, iv, from, TO);
      const rows = b.t.map((t, i) =>
        JSON.stringify({ interval: iv, instrument_token: tok, ts: Math.round(t / 1000), open: b.o[i], high: b.h[i], low: b.l[i], close: b.c[i], volume: Math.round(b.v[i] ?? 0), oi: 0, source: 1, version: 10 }),
      );
      if (rows.length) await ch("INSERT INTO ohlcv_in.candles FORMAT JSONEachRow", rows.join("\n"));
      if (iv === "day" && b.c.length) lastClose[tok] = b.c.at(-1);
      counts.push(`${tf} ${rows.length}`);
    }
    console.log(`  NSE:${sym}: ${counts.join(", ")}`);
  }
  // a best bid/ask at the last close (delayed, from the last session)
  const q = Object.entries(lastClose).map(([tok, c]) => JSON.stringify({
    provider: "dhan", instrument_token: +tok, ts: Date.parse(`${TO}T15:29:59+05:30`) / 1000, bid: +(c - 0.05).toFixed(2), bid_size: 120,
    ask: +(c + 0.05).toFixed(2), ask_size: 95, bid_exchange: "NSE", ask_exchange: "NSE", source: 1,
  }));
  await ch("INSERT INTO ohlcv_in.quotes_latest FORMAT JSONEachRow", q.join("\n"));
  for (const d of ["listing_by_token", "listing_by_symbol", "listing_info"]) await ch(`SYSTEM RELOAD DICTIONARY market_data_hub.${d}`);
  console.log("guide-shots seed: done");
}
main().catch((e) => {
  console.error(e.message);
  process.exit(1);
});
