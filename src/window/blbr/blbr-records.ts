/*
 * The Blbr records panel's rows (specs/blbr.md REQ-BLBR-007): the chart's bars, oldest first, each with its BL/BR
 * Trend, Bull, Bear, Bull % and Bear % (src/data/blbr.ts), with the RSI (14) and the gain, loss and averages it is
 * computed from (REQ-BLBR-013), and their CSV (the same rows and columns as the table).
 */
import { taCore } from "oakscriptjs";
import { blbr, blbrLabel, type BlbrBar, type BlbrSide } from "../../data/blbr";
import { csvField } from "../screener/screener-csv";

export type BlbrRecord = {
  time: number;
  open: number;
  high: number;
  low: number;
  close: number;
  volume: number | null;
  /** The signal on this bar: its label and side. */
  label: string | null;
  side: BlbrSide | null;
  /** RSI (14) on close and its parts: the close's rise and fall from the previous bar, and their Wilder averages. */
  rsi: number | null;
  gain: number | null;
  loss: number | null;
  avgGain: number | null;
  avgLoss: number | null;
  bull: number | null;
  bear: number | null;
  bullPct: number | null;
  bearPct: number | null;
};

/** The RSI's length: the bars in an average's window. */
export const RSI_LENGTH = 14;

export type RsiPart = { rsi: number | null; gain: number | null; loss: number | null; avgGain: number | null; avgLoss: number | null };

/**
 * RSI on close with its parts, one per bar: the chart's RSI (oakscriptjs `ta.rsi`), Wilder's averages (`ta.rma`, seeded
 * with the mean of the first `length` values). The first bar has no change; bars before `length + 1` have no averages.
 */
export function rsiOf(closes: readonly number[], length = RSI_LENGTH): RsiPart[] {
  const gains = closes.map((c, i) => (i === 0 ? NaN : Math.max(c - closes[i - 1], 0)));
  const losses = closes.map((c, i) => (i === 0 ? NaN : Math.max(closes[i - 1] - c, 0)));
  const avgGains = taCore.rma(gains, length);
  const avgLosses = taCore.rma(losses, length);
  const v = (x: number | undefined) => (x === undefined || !Number.isFinite(x) ? null : x);
  return closes.map((_, i) => {
    const g = v(avgGains[i]);
    const l = v(avgLosses[i]);
    const rsi = g === null || l === null ? null : l === 0 ? 100 : g === 0 ? 0 : 100 - 100 / (1 + g / l);
    return { rsi, gain: v(gains[i]), loss: v(losses[i]), avgGain: g, avgLoss: l };
  });
}

/** The rows an average on row `index` is taken over: that row and the `length - 1` before it; null without an average. */
export function windowOf(records: readonly Pick<BlbrRecord, "avgGain">[], index: number, length = RSI_LENGTH): { first: number; last: number } | null {
  if (records[index]?.avgGain == null) return null;
  return { first: Math.max(0, index - length + 1), last: index };
}

/** A clicked average: its bar's time (rows shift when older history loads) and side. */
export type RsiPick = { time: number; side: "gain" | "loss" };

/** Clicking an average: the same one again clears the highlight, another moves it. */
export function togglePick(current: RsiPick | null, next: RsiPick): RsiPick | null {
  return current && current.time === next.time && current.side === next.side ? null : next;
}

/** The highlighted cells for a pick: the rows of its average's window and the column (gains or losses). */
export function pickedCells(records: readonly Pick<BlbrRecord, "time" | "avgGain">[], pick: RsiPick | null): { first: number; last: number; side: RsiPick["side"] } | null {
  if (!pick) return null;
  const w = windowOf(records, records.findIndex((r) => r.time === pick.time));
  return w && { ...w, side: pick.side };
}

/** One record per bar, in the bars' order (oldest first). */
export function recordsOf(bars: readonly BlbrBar[]): BlbrRecord[] {
  const points = blbr(bars);
  const rsi = rsiOf(bars.map((b) => b.close));
  return bars.map((b, i) => {
    const p = points[i];
    const r = rsi[i];
    return {
      time: b.time,
      open: b.open,
      high: b.high,
      low: b.low,
      close: b.close,
      volume: b.volume ?? null,
      label: p.signal ? blbrLabel(p.signal) : null,
      side: p.signal?.side ?? null,
      rsi: r.rsi,
      gain: r.gain,
      loss: r.loss,
      avgGain: r.avgGain,
      avgLoss: r.avgLoss,
      bull: p.bull,
      bear: p.bear,
      bullPct: p.bullPct,
      bearPct: p.bearPct,
    };
  });
}

/** The newest bar's Trend: the latest signal's label and the bars since it; null without one. */
export function latestTrend(bars: readonly BlbrBar[]): { label: string; side: BlbrSide; barsAgo: number; bull: number; bear: number } | null {
  const all = blbr(bars);
  const last = all[all.length - 1];
  if (!last?.latest || last.bull === null || last.bear === null) return null;
  return { label: blbrLabel(last.latest), side: last.latest.side, barsAgo: last.latest.barsAgo, bull: last.bull, bear: last.bear };
}

/** A bar's date in `timeZone`: dd/mm/yyyy, with HH:MM for an intraday bar. */
export function recordDate(sec: number, timeZone: string, intraday: boolean): string {
  let parts: Intl.DateTimeFormatPart[];
  try {
    parts = new Intl.DateTimeFormat("en-GB", { timeZone, year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", hourCycle: "h23" }).formatToParts(sec * 1000);
  } catch {
    parts = new Intl.DateTimeFormat("en-GB", { timeZone: "UTC", year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", hourCycle: "h23" }).formatToParts(sec * 1000);
  }
  const v = (t: string) => parts.find((p) => p.type === t)?.value ?? "";
  const date = `${v("day")}/${v("month")}/${v("year")}`;
  return intraday ? `${date} ${v("hour")}:${v("minute")}` : date;
}

/** The table's columns, in order (the CSV's header). */
export const RECORD_COLUMNS = ["Date", "Open", "High", "Low", "Close", "Volume", "Trend", "RSI (14)", "Gain", "Loss", "Avg Gain", "Avg Loss", "Bull", "Bear", "Bull %", "Bear %"] as const;

/** The records as CSV: the table's columns and rows, in its order; full precision, % values in percent. */
export function recordsCsv(records: readonly BlbrRecord[], date: (sec: number) => string): string {
  const n = (v: number | null) => (v === null ? "" : String(v));
  const lines = records.map((r) =>
    [date(r.time), n(r.open), n(r.high), n(r.low), n(r.close), n(r.volume), r.label ?? "", n(r.rsi), n(r.gain), n(r.loss), n(r.avgGain), n(r.avgLoss), n(r.bull), n(r.bear), n(r.bullPct), n(r.bearPct)].map(csvField).join(","),
  );
  return [RECORD_COLUMNS.join(","), ...lines].join("\n");
}
