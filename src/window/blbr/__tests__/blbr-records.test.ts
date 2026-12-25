import { describe, expect, it } from "vitest";
import fixture from "../../../data/__tests__/fixtures/blbr-hindzinc.json";
import { latestTrend, recordDate, recordsCsv, recordsOf } from "../blbr-records";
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
  expect(csv[0]).toBe("Date,Open,High,Low,Close,Volume,Trend,Bull,Bear,Bull %,Bear %");
  expect(csv.length).toBe(4);
  expect(csv[2]).toBe("13/05/2026,660,676.8,659.95,667.1,12976174,Bl9,676.8,639.2,1.45,-4.18");
}

function intradayRowsShowTheTime() {
  // 09:15 in Kolkata.
  expect(recordDate(Date.UTC(2026, 4, 14, 3, 45) / 1000, "Asia/Kolkata", true)).toBe("14/05/2026 09:15");
}

describe("Blbr records", () => {
  it("lists the bars oldest first with the sheet's values (REQ-BLBR-007.A1)", theNewestRowsReadAsTheSheet);
  it("computes on the bars of the chart's interval (REQ-BLBR-007.A2)", anotherIntervalsBarsGiveTheirOwnRows);
  it("downloads the table's rows and columns (REQ-BLBR-007.A3)", theCsvIsTheTable);
  it("dates intraday rows with the time", intradayRowsShowTheTime);
});
