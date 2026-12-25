import { describe, expect, it } from "vitest";
import fixture from "../../../data/__tests__/fixtures/blbr-hindzinc.json";
import { taCore } from "oakscriptjs";
import { latestTrend, recordDate, recordsCsv, pickedCells, recordsOf, rsiOf, togglePick, windowOf } from "../blbr-records";
import type { BlbrBar } from "../../../data/blbr";

const bars = fixture.bars as BlbrBar[];
const date = (sec: number) => recordDate(sec, "UTC", false);

function theNewestRowsReadAsTheSheet() {
  const rows = recordsOf(bars);
  expect(rows.length).toBe(bars.length);
  const [prev, last] = rows.slice(-2);
  expect([date(prev.time), prev.label, prev.bull, prev.bear]).toEqual(["13/05/2026", "Bl9", 676.8, 639.2]);
  expect([date(last.time), last.label, last.bull, last.bear, last.bullPct]).toEqual(["14/05/2026", null, 676.8, 639.2, 1.13]);
  // Oldest first.
  expect(rows.every((r, i) => i === 0 || r.time > rows[i - 1].time)).toBe(true);
  expect(latestTrend(bars)).toMatchObject({ label: "Bl9", barsAgo: 1 });
}

function anotherIntervalsBarsGiveTheirOwnRows() {
  // Weekly bars: every fifth bar's range, as a coarser chart would hold.
  const weekly: BlbrBar[] = [];
  for (let i = 0; i < bars.length; i += 5) {
    const w = bars.slice(i, i + 5);
    weekly.push({ time: w[0].time, open: w[0].open, high: Math.max(...w.map((b) => b.high)), low: Math.min(...w.map((b) => b.low)), close: w[w.length - 1].close });
  }
  const rows = recordsOf(weekly);
  expect(rows.length).toBe(weekly.length);
  expect(rows.map((r) => r.label)).not.toEqual(recordsOf(bars).slice(0, rows.length).map((r) => r.label));
}

function theCsvIsTheTable() {
  const rows = recordsOf(bars).slice(-3);
  const csv = recordsCsv(rows, date).split("\n");
  expect(csv[0]).toBe("Date,Open,High,Low,Close,Volume,Trend,RSI (14),Gain,Loss,Avg Gain,Avg Loss,Bull,Bear,Bull %,Bear %");
  expect(csv.length).toBe(4);
  const r = rows[1];
  expect(csv[2]).toBe(`13/05/2026,660,676.8,659.95,667.1,12976174,Bl9,${r.rsi},${r.gain},${r.loss},${r.avgGain},${r.avgLoss},676.8,639.2,1.45,-4.18`);
}

function intradayRowsShowTheTime() {
  // 09:15 in Kolkata.
  expect(recordDate(Date.UTC(2026, 4, 14, 3, 45) / 1000, "Asia/Kolkata", true)).toBe("14/05/2026 09:15");
}

function theRsiMatchesTheChartsRsi() {
  const closes = bars.map((b) => b.close);
  const chart = taCore.rsi(closes, 14);
  const rows = recordsOf(bars);
  rows.forEach((r, i) => {
    if (Number.isFinite(chart[i])) expect(r.rsi).toBeCloseTo(chart[i], 9);
    else expect(r.rsi).toBeNull();
  });
  expect(rows.filter((r) => r.rsi !== null).length).toBe(bars.length - 14);
}

function theAveragesAreWildersOverFourteenBars() {
  const closes = bars.map((b) => b.close);
  const rows = recordsOf(bars);
  // Bar 1 has no change; bars 1 to 14 no averages.
  expect([rows[0].gain, rows[0].loss]).toEqual([null, null]);
  expect(rows.slice(0, 14).every((r) => r.avgGain === null && r.avgLoss === null && r.rsi === null)).toBe(true);
  const change = (i: number) => closes[i] - closes[i - 1];
  expect(rows[1].gain).toBeCloseTo(Math.max(change(1), 0), 9);
  expect(rows[1].loss).toBeCloseTo(Math.max(-change(1), 0), 9);
  // Bar 15 (index 14): the mean of the gains of bars 2 to 15; bar 16: Wilder's step.
  const mean = (k: "gain" | "loss") => rows.slice(1, 15).reduce((s, r) => s + (r[k] ?? 0), 0) / 14;
  expect(rows[14].avgGain).toBeCloseTo(mean("gain"), 9);
  expect(rows[14].avgLoss).toBeCloseTo(mean("loss"), 9);
  expect(rows[15].avgGain).toBeCloseTo((rows[14].avgGain! * 13 + rows[15].gain!) / 14, 9);
  expect(rows[15].avgLoss).toBeCloseTo((rows[14].avgLoss! * 13 + rows[15].loss!) / 14, 9);
  // Only rises: RSI 100; only falls: RSI 0.
  expect(rsiOf(Array.from({ length: 20 }, (_, i) => 10 + i))[19].rsi).toBe(100);
  expect(rsiOf(Array.from({ length: 20 }, (_, i) => 30 - i))[19].rsi).toBe(0);
}

function anAveragesWindowIsItsBarAndTheThirteenBefore() {
  const rows = recordsOf(bars);
  expect(windowOf(rows, 14)).toEqual({ first: 1, last: 14 });
  expect(windowOf(rows, 100)).toEqual({ first: 87, last: 100 });
  expect(windowOf(rows, 13)).toBeNull();
  expect(windowOf(rows, rows.length)).toBeNull();
}

function clickingAnAverageHighlightsItsWindow() {
  const rows = recordsOf(bars);
  const t = rows[100].time;
  // Avg Gain on row 100: the Gain cells of rows 87 to 100.
  let pick = togglePick(null, { time: t, side: "gain" });
  expect(pickedCells(rows, pick)).toEqual({ first: 87, last: 100, side: "gain" });
  // The same cell again clears it.
  pick = togglePick(pick, { time: t, side: "gain" });
  expect(pickedCells(rows, pick)).toBeNull();
  // Its Avg Loss: the Loss cells of the same rows; another row's average moves the highlight.
  pick = togglePick(pick, { time: t, side: "loss" });
  expect(pickedCells(rows, pick)).toEqual({ first: 87, last: 100, side: "loss" });
  pick = togglePick(pick, { time: rows[120].time, side: "gain" });
  expect(pickedCells(rows, pick)).toEqual({ first: 107, last: 120, side: "gain" });
  // Older history loading in front: the highlight stays on the same bars.
  const more = recordsOf([...Array.from({ length: 5 }, (_, i) => ({ ...bars[0], time: bars[0].time - (5 - i) * 86400 })), ...bars]);
  expect(pickedCells(more, pick)).toEqual({ first: 112, last: 125, side: "gain" });
}

describe("Blbr records", () => {
  it("lists the bars oldest first with the sheet's values (REQ-BLBR-007.A1)", theNewestRowsReadAsTheSheet);
  it("computes on the bars of the chart's interval (REQ-BLBR-007.A2)", anotherIntervalsBarsGiveTheirOwnRows);
  it("downloads the table's rows and columns (REQ-BLBR-007.A3)", theCsvIsTheTable);
  it("dates intraday rows with the time", intradayRowsShowTheTime);
  it("shows the chart's RSI (14) on each bar (REQ-BLBR-013.A1)", theRsiMatchesTheChartsRsi);
  it("averages gains and losses Wilder's way over 14 bars (REQ-BLBR-013.A2, A3)", theAveragesAreWildersOverFourteenBars);
  it("takes an average's window as its bar and the 13 before (REQ-BLBR-013.A4)", anAveragesWindowIsItsBarAndTheThirteenBefore);
  it("highlights the clicked average's 14 gains or losses, and clears on a second click (REQ-BLBR-013.A4)", clickingAnAverageHighlightsItsWindow);
});
