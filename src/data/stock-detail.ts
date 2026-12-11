/*
 * The Stock panel's data (specs/stock-panel.md): a plugin stock's quote detail, trades, money flow and sector
 * (src-tauri/src/plugins/detail.rs), and the number formats the panel shows them in. A part the symbol's plugin
 * doesn't give rejects with UNSUPPORTED.
 */
import { commands, events } from "../bindings";
import type * as B from "../bindings";
import { localNumber } from "../i18n/format";

export type { ExtendedQuote, Plate, QuoteDetail } from "../bindings";
type QuoteDetail = B.QuoteDetail;

// The bindings type every Rust f64 as `number | null`; the host never sends null for these, so they are read as numbers.
const n = (v: number | null | undefined): number => (v != null && Number.isFinite(v) ? v : 0);

export type Trade = { timeMs: number; price: number; volume: number; direction: number; special: boolean };
export type SizeMoney = { xl: number; l: number; m: number; s: number };
export type FlowPoint = Omit<B.FlowPoint, "time"> & { time: number };
export type MoneyFlow = { inflow: SizeMoney; outflow: SizeMoney; time: number | null; flow: FlowPoint[] };
export type SectorMember = { symbol: string; name: string; price: number; changePercent: number | null; volume: number | null; turnover: number | null };
export type Sector = { plates: B.Plate[]; plate: string; members: SectorMember[]; total: number };
export type ShortVolumeDay = { date: string; short: number; total: number; nasdaqShort: number; nyseShort: number };
export type ShortVolume = { days: ShortVolumeDay[]; unread: string | null };
export type ShortInterest = { date: string; shortInterest: number; avgDailyVolume: number | null; daysToCover: number | null; changePercent: number | null };

const trade = (t: B.Trade): Trade => ({ ...t, timeMs: n(t.timeMs), price: n(t.price), volume: n(t.volume) });
const sizes = (m: B.SizeMoney): SizeMoney => ({ xl: n(m.xl), l: n(m.l), m: n(m.m), s: n(m.s) });

export const UNSUPPORTED = "UNSUPPORTED";

async function unwrap<T>(p: Promise<{ status: "ok"; data: T } | { status: "error"; error: string }>): Promise<T> {
  const r = await p;
  if (r.status === "error") throw new Error(r.error);
  return r.data;
}

export const isUnsupported = (e: unknown): boolean => e instanceof Error && e.message === UNSUPPORTED;

export const quoteDetail = (symbol: string): Promise<QuoteDetail> => unwrap(commands.pluginQuoteDetail(symbol));
export const recentTrades = async (symbol: string, count = 1000): Promise<Trade[]> => (await unwrap(commands.pluginTrades(symbol, count))).map(trade);
export type FlowPeriod = "intraday" | "day" | "week" | "month";
export async function moneyFlow(symbol: string, period: FlowPeriod): Promise<MoneyFlow> {
  const f = await unwrap(commands.pluginMoneyFlow(symbol, period));
  return { inflow: sizes(f.inflow), outflow: sizes(f.outflow), time: f.time, flow: f.flow.map((p) => ({ ...p, time: n(p.time) })) };
}
export async function sector(symbol: string, plate?: string): Promise<Sector> {
  const s = await unwrap(commands.pluginSector(symbol, plate ?? null));
  return { ...s, members: s.members.map((m) => ({ ...m, price: n(m.price) })) };
}

/** This window's Stock panel shows the trades of `symbol` (null: none). */
export const watchTrades = (symbol: string | null): void => void commands.pluginWatchTrades(symbol).catch(() => {});

/** New live trades of a watched symbol. */
export function onTrades(fn: (symbol: string, trades: Trade[]) => void): () => void {
  let stop: (() => void) | null = null;
  let gone = false;
  void events.pluginTrades.listen((e) => fn(e.payload.symbol, e.payload.trades.map(trade))).then((u) => (gone ? u() : (stop = u)));
  return () => {
    gone = true;
    stop?.();
  };
}

// ── Formats ──────────────────────────────────────────────────────────────────

export const DASH = "—";

const ok = (n: number | null | undefined): n is number => n != null && Number.isFinite(n);

/** 206.44M, 31.33B, 3.66T, 12.53K; below 1000 as is (two decimals at most). */
export function compact(n: number | null | undefined, digits = 2): string {
  if (!ok(n)) return DASH;
  const a = Math.abs(n);
  const [d, s] = a >= 1e12 ? [1e12, "T"] : a >= 1e9 ? [1e9, "B"] : a >= 1e6 ? [1e6, "M"] : a >= 1e4 ? [1e3, "K"] : [1, ""];
  const text = s ? (n / d).toFixed(digits) : Number.isInteger(n) ? n.toLocaleString("en-US") : n.toFixed(digits);
  return localNumber(text) + s;
}

/** A percent as plugins send it (0.89 is 0.89%). */
export function percent(n: number | null | undefined, signed = false): string {
  if (!ok(n)) return DASH;
  return localNumber(`${signed && n > 0 ? "+" : ""}${n.toFixed(2)}`) + "%";
}

export function fixed(n: number | null | undefined, digits = 2, signed = false): string {
  if (!ok(n)) return DASH;
  return localNumber(`${signed && n > 0 ? "+" : ""}${n.toFixed(digits)}`);
}

/** Price digits: the decimals of the symbol's tick, 2 at least, 3 for prices under 1000 (moomoo shows 151.720). */
export function priceDigits(price: number | null | undefined): number {
  if (!ok(price)) return 2;
  return Math.abs(price) < 1 ? 4 : Math.abs(price) < 1000 ? 3 : 2;
}

/** -1, 0 or 1: how `value` stands against the previous close (its colour). */
export function against(value: number | null | undefined, prevClose: number | null | undefined): -1 | 0 | 1 {
  if (!ok(value) || !ok(prevClose) || value === prevClose) return 0;
  return value > prevClose ? 1 : -1;
}

export const toneClass = (t: -1 | 0 | 1): string => (t > 0 ? "is-up" : t < 0 ? "is-down" : "");

// ── FINRA short data (src-tauri/src/short_data.rs) ───────────────────────────

/** Short data is of US stocks: rejects with US_ONLY for another market's. */
export const US_ONLY = "US_ONLY";
export async function shortVolume(symbol: string): Promise<ShortVolume> {
  const v = await unwrap(commands.shortVolume(symbol));
  return { unread: v.unread, days: v.days.map((d) => ({ date: d.date, short: n(d.short), total: n(d.total), nasdaqShort: n(d.nasdaqShort), nyseShort: n(d.nyseShort) })) };
}
export async function shortInterest(symbol: string): Promise<ShortInterest[]> {
  return (await unwrap(commands.shortInterest(symbol))).map((r) => ({ ...r, shortInterest: n(r.shortInterest) }));
}
