/*
 * The files the guide's import dialogs read, made from the bars in the stack's ClickHouse (seed.mjs): a trade
 * journal CSV and the daily and 5-minute bar files of a local series.
 */
import fs from "node:fs";
import path from "node:path";

const CH = process.env.GUIDE_CH ?? "http://127.0.0.1:25123";
async function rows(sql) {
  const r = await fetch(`${CH}/`, { method: "POST", body: `${sql} FORMAT TabSeparated` });
  if (!r.ok) throw new Error(`ClickHouse: ${(await r.text()).slice(0, 200)}`);
  return (await r.text()).trim().split("\n").filter(Boolean).map((l) => l.split("\t"));
}
const TOKENS = { RELIANCE: 2885, HDFCBANK: 1333, TCS: 11536, INFY: 1594, ICICIBANK: 4963, "NIFTY 50": 13 };

// symbol, side, quantity, entry (IST), exit (IST)
const TRADES = [
  ["RELIANCE", "Short", 40, "2026-09-08 10:15", "2026-09-22 14:15"],
  ["RELIANCE", "Long", 40, "2026-10-27 09:15", "2026-11-12 14:15"],
  ["HDFCBANK", "Long", 25, "2026-09-01 11:15", "2026-09-15 13:15"],
  ["HDFCBANK", "Short", 25, "2026-11-03 10:15", "2026-11-17 14:15"],
  ["TCS", "Long", 15, "2026-10-20 09:15", "2026-11-03 14:15"],
  ["INFY", "Long", 30, "2026-09-15 10:15", "2026-10-06 14:15"],
  ["INFY", "Short", 30, "2026-11-18 09:15", "2026-12-02 13:15"],
];

async function priceAt(sym, ts) {
  const r = await rows(`SELECT close FROM ohlcv_in.candles FINAL WHERE interval = '60minute' AND instrument_token = ${TOKENS[sym]}
    AND ts <= toDateTime('${ts}:00', 'Asia/Kolkata') ORDER BY ts DESC LIMIT 1`);
  if (!r.length) throw new Error(`no hourly bar of ${sym} at ${ts}`);
  return Number(r[0][0]);
}

/** trades.csv: one row per trade, as a broker's export has them. */
export async function journalCsv(dir) {
  const lines = ["Symbol,Side,Qty,Entry time,Entry price,Exit time,Exit price,Fees"];
  for (const [sym, side, qty, a, b] of TRADES) {
    lines.push([`NSE:${sym}`, side, qty, a, (await priceAt(sym, a)).toFixed(2), b, (await priceAt(sym, b)).toFixed(2), "20.00"].join(","));
  }
  const f = path.join(dir, "trades.csv");
  fs.writeFileSync(f, `${lines.join("\n")}\n`);
  return f;
}

/** NIFTY_1D.csv and NIFTY_5.csv: the NIFTY 50's daily and 5-minute bars, times in India time without an offset. */
export async function localSeries(dir) {
  const out = [];
  for (const [iv, name, fmt] of [["day", "NIFTY_1D.csv", "%Y-%m-%d"], ["5minute", "NIFTY_5.csv", "%Y-%m-%dT%H:%i:00+05:30"]]) {
    const r = await rows(`SELECT formatDateTime(ts, '${fmt}', 'Asia/Kolkata'), open, high, low, close, volume FROM ohlcv_in.candles FINAL
      WHERE interval = '${iv}' AND instrument_token = 13 ORDER BY ts`);
    const f = path.join(dir, name);
    fs.writeFileSync(f, `Date,Open,High,Low,Close,Volume\n${r.map((x) => x.join(",")).join("\n")}\n`);
    out.push(f);
  }
  return out;
}
