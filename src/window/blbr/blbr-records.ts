/*
 * The Blbr records panel's rows (specs/blbr.md REQ-BLBR-007): the chart's bars, oldest first, each with its BL/BR
 * Trend, Bull, Bear, Bull % and Bear % (src/data/blbr.ts), and their CSV (the same rows and columns as the table).
 */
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
  bull: number | null;
  bear: number | null;
  bullPct: number | null;
  bearPct: number | null;
};

/** One record per bar, in the bars' order (oldest first). */
export function recordsOf(bars: readonly BlbrBar[]): BlbrRecord[] {
  const points = blbr(bars);
  return bars.map((b, i) => {
    const p = points[i];
    return {
      time: b.time,
      open: b.open,
      high: b.high,
      low: b.low,
      close: b.close,
      volume: b.volume ?? null,
      label: p.signal ? blbrLabel(p.signal) : null,
      side: p.signal?.side ?? null,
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
export const RECORD_COLUMNS = ["Date", "Open", "High", "Low", "Close", "Volume", "Trend", "Bull", "Bear", "Bull %", "Bear %"] as const;

/** The records as CSV: the table's columns and rows, in its order; full precision, % values in percent. */
export function recordsCsv(records: readonly BlbrRecord[], date: (sec: number) => string): string {
  const n = (v: number | null) => (v === null ? "" : String(v));
  const lines = records.map((r) =>
    [date(r.time), n(r.open), n(r.high), n(r.low), n(r.close), n(r.volume), r.label ?? "", n(r.bull), n(r.bear), n(r.bullPct), n(r.bearPct)].map(csvField).join(","),
  );
  return [RECORD_COLUMNS.join(","), ...lines].join("\n");
}
