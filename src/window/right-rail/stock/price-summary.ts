/*
 * The Quotes tab's numbers (REQ-STOCK-005): the day's volume by price (Summary) built from trades and their direction,
 * the trades list kept newest first, and the small chart's bars (ranges, week and month bars, moving average).
 */
import type { Candle } from "../../../bindings";
import type { Trade } from "../../../data/stock-detail";

export type PriceRow = { price: number; buy: number; sell: number; neutral: number; size: number; pct: number };

/** Volume by price of `trades`: buyers', sellers' and neither's, and each price's share of the whole. */
export function summarize(trades: readonly Trade[]): PriceRow[] {
  const by = new Map<number, PriceRow>();
  let total = 0;
  for (const t of trades) {
    if (!(t.volume > 0)) continue;
    const key = Math.round(t.price * 1e6) / 1e6;
    let r = by.get(key);
    if (!r) by.set(key, (r = { price: key, buy: 0, sell: 0, neutral: 0, size: 0, pct: 0 }));
    if (t.direction > 0) r.buy += t.volume;
    else if (t.direction < 0) r.sell += t.volume;
    else r.neutral += t.volume;
    r.size += t.volume;
    total += t.volume;
  }
  const rows = [...by.values()];
  for (const r of rows) r.pct = total > 0 ? (r.size / total) * 100 : 0;
  return rows.sort((a, b) => b.price - a.price);
}

export type SummaryKey = "price" | "buy" | "sell" | "size" | "pct";

export function sortRows(rows: readonly PriceRow[], key: SummaryKey, desc: boolean): PriceRow[] {
  const out = [...rows].sort((a, b) => a[key] - b[key] || a.price - b.price);
  return desc ? out.reverse() : out;
}

/** Trades kept for the list and the summary: the newest `max`, a trade never twice (a push of trades already read). */
export function mergeTrades(kept: readonly Trade[], incoming: readonly Trade[], max = 20_000): Trade[] {
  const seen = new Set(kept.map(key));
  const added = incoming.filter((t) => !seen.has(key(t)));
  const all = [...kept, ...added].sort((a, b) => a.timeMs - b.timeMs);
  return all.length > max ? all.slice(all.length - max) : all;
}

const key = (t: Trade) => `${t.timeMs}|${t.price}|${t.volume}|${t.direction}`;

// ── Small chart ──────────────────────────────────────────────────────────────

export type Range = "5D" | "1M" | "3M" | "YTD" | "1Y" | "5Y";
export type BarSize = "1" | "5" | "D" | "W" | "M";
export const RANGES: Range[] = ["5D", "1M", "3M", "YTD", "1Y", "5Y"];

/** The bar sizes a range offers, the first its default. */
export function sizesOf(range: Range): BarSize[] {
  return range === "5D" ? ["5", "1"] : ["D", "W", "M"];
}

/** Calendar days to read for a range at `nowSec` (a few more, for weekends and the moving average). */
export function daysOf(range: Range, nowSec: number): number {
  const d = new Date(nowSec * 1000);
  const ytd = Math.ceil((nowSec * 1000 - Date.UTC(d.getUTCFullYear(), 0, 1)) / 86_400_000) + 1;
  return { "5D": 8, "1M": 31, "3M": 92, YTD: ytd, "1Y": 366, "5Y": 1830 }[range];
}

/** The first bar time a range shows. */
export function rangeStart(range: Range, nowSec: number, bars: readonly { time: number }[]): number {
  if (range === "5D") {
    // The last five trading days present.
    const days = [...new Set(bars.map((b) => Math.floor((b.time - 5 * 3600) / 86_400)))].sort((a, b) => a - b);
    const first = days[Math.max(0, days.length - 5)];
    return first == null ? 0 : first * 86_400;
  }
  if (range === "YTD") return Date.UTC(new Date(nowSec * 1000).getUTCFullYear(), 0, 1) / 1000;
  return nowSec - daysOf(range, nowSec) * 86_400;
}

export type Bar = { time: number; open: number; high: number; low: number; close: number; volume: number };

export function cleanBars(rows: readonly Candle[]): Bar[] {
  return rows
    .filter((c) => c.time != null && c.open != null && c.high != null && c.low != null && c.close != null)
    .map((c) => ({ time: c.time!, open: c.open!, high: c.high!, low: c.low!, close: c.close!, volume: c.volume ?? 0 }))
    .sort((a, b) => a.time - b.time);
}

/** Daily bars into week (from Monday) or month bars, by their UTC calendar date. */
export function group(daily: readonly Bar[], size: "W" | "M"): Bar[] {
  const out: Bar[] = [];
  let cur: Bar | null = null;
  let curKey = "";
  for (const b of daily) {
    const d = new Date(b.time * 1000);
    const k =
      size === "M"
        ? `${d.getUTCFullYear()}-${d.getUTCMonth()}`
        : String(Math.floor((b.time / 86_400 + 3) / 7)); // 1970-01-01 was a Thursday: weeks from Monday.
    if (k !== curKey || !cur) {
      cur = { ...b };
      curKey = k;
      out.push(cur);
    } else {
      cur.high = Math.max(cur.high, b.high);
      cur.low = Math.min(cur.low, b.low);
      cur.close = b.close;
      cur.volume += b.volume;
    }
  }
  return out;
}

/** The `n`-bar moving average of volume (null before `n` bars). */
export function volumeAverage(bars: readonly Bar[], n = 5): (number | null)[] {
  let sum = 0;
  return bars.map((b, i) => {
    sum += b.volume;
    if (i >= n) sum -= bars[i - n].volume;
    return i >= n - 1 ? sum / n : null;
  });
}

/** The last bar moved by a live price. */
export function withLivePrice(bars: readonly Bar[], price: number | null | undefined): Bar[] {
  if (price == null || !Number.isFinite(price) || bars.length === 0) return bars as Bar[];
  const last = bars[bars.length - 1];
  return [...bars.slice(0, -1), { ...last, close: price, high: Math.max(last.high, price), low: Math.min(last.low, price) }];
}
