import { describe, expect, it, vi } from "vitest";

vi.mock("../../../bindings", () => ({ commands: {}, events: {} }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("../../../data/quotes", () => ({ quoteFor: () => undefined }));
vi.mock("../../../data/datafeed", () => ({ getBarsBefore: vi.fn(), getLatestNews: vi.fn(), getTickerInfo: vi.fn() }));
vi.mock("../../../data/subscriptions", () => ({ setSubscription: vi.fn(), clearSubscription: vi.fn() }));
vi.mock("../../../data/kv", () => ({ getItem: () => null, setItem: () => {} }));

import { against, compact, percent } from "../../../data/stock-detail";
import type { QuoteDetail } from "../../../data/stock-detail";
import { cleanBars, group, mergeTrades, rangeStart, sizesOf, sortRows, summarize, volumeAverage, withLivePrice } from "../stock/price-summary";
import { COLLAPSED_ROWS, rows, timeText } from "../stock/StockHeader";
import { recentNews } from "../stock/StockNews";
import { sortMembers } from "../stock/SectorsTab";
import { shares, totalIn, totalOut } from "../stock/MoneyFlowTab";
import { closeOn } from "../stock/AnalysisTab";
import { withLive } from "../stock/StockPanel";

const empty = (): QuoteDetail =>
  Object.fromEntries(
    ["price", "time", "prevClose", "open", "high", "low", "volume", "turnover", "high52w", "low52w", "highest", "lowest", "bidAskRatio", "lotSize", "volumeRatio", "turnoverRate", "rangePercent", "avgPrice", "peTtm", "peLfy", "peForward", "pb", "dividendTtm", "dividendYieldTtm", "marketCap", "floatMarketCap", "shares", "floatShares", "iv", "ivRank", "beta", "extended", "futures"].map((k) => [k, null]),
  ) as unknown as QuoteDetail;

// specs/stock-panel.md REQ-STOCK-002
describe("Stock panel header", stockPanelHeader);

function stockPanelHeader() {
  it("formats large numbers and percentages as moomoo does (A4)", () => {
    expect(compact(206_440_000)).toBe("206.44M");
    expect(compact(3_660_000_000_000)).toBe("3.66T");
    expect(compact(31_330_000_000)).toBe("31.33B");
    expect(compact(12_530)).toBe("12.53K");
    expect(compact(2136)).toBe("2,136");
    expect(percent(0.89)).toBe("0.89%");
    expect(percent(-3, true)).toBe("-3.00%");
  });

  it("shows ten rows of three in moomoo's order, three when collapsed (A3)", () => {
    const r = rows();
    expect(r).toHaveLength(10);
    expect(r.slice(0, COLLAPSED_ROWS).map((row) => row[0]?.label)).toEqual(["High", "Low", "Volume"]);
    expect(r.flat().filter(Boolean)).toHaveLength(29);
    expect(r[0].map((c) => c?.label)).toEqual(["High", "Open", "Mkt Cap"]);
    expect(r[9][2]).toBeNull();
  });

  it("reads a value the plugin left out as a dash, not 0 (A1, A5)", () => {
    const d = { ...empty(), price: 151.72, prevClose: 156.42, peTtm: null };
    const cells = rows().flat().filter((c) => c !== null);
    const pe = cells.find((c) => c!.label === "P/E TTM")!;
    const iv = cells.find((c) => c!.label === "IV")!;
    expect(pe.value(d)).toBe("—");
    expect(iv.value(d)).toBe("—");
    const prev = cells.find((c) => c!.label === "Prev Close")!;
    expect(prev.value(d)).toBe("156.420");
  });

  it("colours prices against the previous close", () => {
    expect(against(153.43, 156.42)).toBe(-1);
    expect(against(160, 156.42)).toBe(1);
    expect(against(156.42, 156.42)).toBe(0);
    expect(against(null, 156.42)).toBe(0);
  });

  it("moves the price, high and volume with a newer live quote (A2)", () => {
    const d = { ...empty(), price: 151.72, high: 153.43, low: 149.22, volume: 1000 };
    const live = { last: 153.8, dayHigh: null, dayLow: null, volume: 1200, receivedMs: 2000 };
    const out = withLive(d, live, 1000)!;
    expect(out.price).toBe(153.8);
    expect(out.high).toBe(153.8);
    expect(out.low).toBe(149.22);
    expect(out.volume).toBe(1200);
    // An older live quote than the read leaves the read.
    expect(withLive(d, live, 3000)).toBe(d);
  });

  it("writes times in the exchange's zone", () => {
    const t = Date.UTC(2026, 11, 2, 21, 0, 0) / 1000; // 16:00 New York
    expect(timeText(t, "US:NVDA")).toBe("Dec 2 16:00:00 ET");
    expect(timeText(t, "US:NVDA", false)).toBe("16:00 ET");
  });
}

// specs/stock-panel.md REQ-STOCK-004
describe("Stock panel news", stockPanelNews);

function stockPanelNews() {
  it("keeps the last 7 days' headlines, newest first, ten at most (A1, A3)", () => {
    const now = Date.UTC(2026, 11, 3);
    const item = (id: string, ageDays: number) => ({ id, title: id, publisher: "", published: now - ageDays * 86_400_000, url: null, description: null });
    const list = [item("old", 8), item("b", 2), item("a", 1), ...Array.from({ length: 12 }, (_, i) => item(`x${i}`, 3))];
    const out = recentNews(list, now);
    expect(out).toHaveLength(10);
    expect(out[0].id).toBe("a");
    expect(out.some((n) => n.id === "old")).toBe(false);
    expect(recentNews([item("old", 9)], now)).toEqual([]);
  });
}

// specs/stock-panel.md REQ-STOCK-005
describe("Quotes tab", quotesTab);

function quotesTab() {
  const t = (timeMs: number, price: number, volume: number, direction: number) => ({ timeMs, price, volume, direction, special: false });

  it("splits each price's volume by direction and the shares sum to 100% (A3)", () => {
    const rows = summarize([t(1, 151.72, 100, 1), t(2, 151.72, 50, -1), t(3, 151.73, 30, 0), t(4, 151.71, 20, 1)]);
    expect(rows.map((r) => r.price)).toEqual([151.73, 151.72, 151.71]);
    const r = rows[1];
    expect(r.buy + r.sell + r.neutral).toBe(r.size);
    expect([r.buy, r.sell, r.size]).toEqual([100, 50, 150]);
    expect(rows.reduce((s, x) => s + x.pct, 0)).toBeCloseTo(100, 6);
  });

  it("keeps the chosen sort as trades come (A4)", () => {
    const rows = summarize([t(1, 1, 5, 1), t(2, 2, 50, -1), t(3, 3, 10, 0)]);
    expect(sortRows(rows, "size", true).map((r) => r.price)).toEqual([2, 3, 1]);
    expect(sortRows(rows, "price", false).map((r) => r.price)).toEqual([1, 2, 3]);
  });

  it("adds pushed trades once, in time order (A2)", () => {
    const kept = [t(1, 1, 5, 1), t(2, 2, 5, 1)];
    const out = mergeTrades(kept, [t(2, 2, 5, 1), t(3, 3, 5, -1)]);
    expect(out.map((x) => x.timeMs)).toEqual([1, 2, 3]);
    expect(mergeTrades([], [t(1, 1, 1, 0), t(2, 1, 1, 0), t(3, 1, 1, 0)], 2).map((x) => x.timeMs)).toEqual([2, 3]);
  });

  it("builds week and month bars and the volume average (A1)", () => {
    const day = (d: string, c: number, v: number) => ({ time: Date.parse(`${d}T00:00:00Z`) / 1000, open: c, high: c + 1, low: c - 1, close: c, volume: v });
    const daily = [day("2026-11-27", 10, 1), day("2026-11-30", 11, 2), day("2026-12-01", 12, 3), day("2026-12-02", 13, 4)];
    const weeks = group(daily, "W");
    expect(weeks).toHaveLength(2);
    expect(weeks[1]).toMatchObject({ open: 11, close: 13, high: 14, low: 10, volume: 9 });
    const months = group(daily, "M");
    expect(months.map((m) => m.volume)).toEqual([3, 7]);
    expect(volumeAverage(daily, 2)).toEqual([null, 1.5, 2.5, 3.5]);
    expect(withLivePrice(daily, 20)[3]).toMatchObject({ close: 20, high: 20 });
    expect(sizesOf("5D")).toEqual(["5", "1"]);
    expect(cleanBars([{ time: 1, open: 1, high: 1, low: 1, close: null, volume: 1 }])).toEqual([]);
  });

  it("starts YTD on January 1st and 5D on the fifth last trading day", () => {
    const now = Date.UTC(2026, 11, 3) / 1000;
    expect(rangeStart("YTD", now, [])).toBe(Date.UTC(2026, 0, 1) / 1000);
    const bars = [1, 2, 3, 4, 5, 6].map((d) => ({ time: Date.UTC(2026, 10, 20 + d, 15) / 1000 }));
    expect(rangeStart("5D", now, bars)).toBe(Date.UTC(2026, 10, 22) / 1000);
  });
}

// specs/stock-panel.md REQ-STOCK-006
describe("Money Flow tab", moneyFlowTab);

function moneyFlowTab() {
  it("splits the ring into eight shares summing to 100% (A1)", () => {
    const f = { inflow: { xl: 512.76, l: 1498.05, m: 1844.39, s: 2563.87 }, outflow: { xl: 581.18, l: 1686.16, m: 1975.57, s: 2660.94 }, time: null, flow: [] };
    const s = shares(f);
    expect(s).toHaveLength(8);
    expect(s.reduce((a, x) => a + x.pct, 0)).toBeCloseTo(100, 6);
    expect(totalIn(f)).toBeCloseTo(6419.07, 2);
    expect(totalOut(f)).toBeCloseTo(6903.85, 2);
    expect(s[7].pct).toBeCloseTo(19.97, 2);
  });
}

// specs/stock-panel.md REQ-STOCK-007
describe("Analysis tab", analysisTab);

function analysisTab() {
  it("finds the close of a report date and the previous close of a day", () => {
    const bar = (d: string, c: number) => ({ time: Date.parse(`${d}T00:00:00Z`) / 1000, open: c, high: c, low: c, close: c, volume: 0 });
    const bars = [bar("2026-11-27", 1), bar("2026-11-30", 2), bar("2026-12-01", 3)];
    expect(closeOn(bars, "2026-11-30")).toBe(2);
    expect(closeOn(bars, "2026-11-30", true)).toBe(1);
    expect(closeOn(bars, "2026-11-28")).toBe(1);
    expect(closeOn(bars, "2026-11-01")).toBeNull();
  });
}

// specs/stock-panel.md REQ-STOCK-008
describe("Sectors tab", sectorsTab);

function sectorsTab() {
  const m = (symbol: string, changePercent: number | null, volume: number) => ({ symbol, name: symbol, price: 1, changePercent, volume, turnover: null });
  it("ranks by change, highest first, a missing value last (A1, A3)", () => {
    const rows = [m("US:A", 1, 10), m("US:B", 35.59, 5), m("US:C", null, 50), m("US:D", -2, 1)];
    expect(sortMembers(rows, "changePercent", false).map((r) => r.symbol)).toEqual(["US:B", "US:A", "US:D", "US:C"]);
    expect(sortMembers(rows, "volume", false).map((r) => r.symbol)).toEqual(["US:C", "US:A", "US:B", "US:D"]);
    expect(sortMembers(rows, "symbol", true).map((r) => r.symbol)).toEqual(["US:A", "US:B", "US:C", "US:D"]);
  });
}
