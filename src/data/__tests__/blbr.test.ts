import { describe, expect, it } from "vitest";
import { blbr, blbrDigest, blbrLabel, labelOfSigned, randomBars, type BlbrBar } from "../blbr";
import fixture from "./fixtures/blbr-hindzinc.json";

type SheetBar = BlbrBar & { trend: string | null; bull: number | null; bear: number | null; bullPct: number | null; bearPct: number | null };
const sheet = fixture.bars as SheetBar[];

/** Bars from closes, each bar's range ±1 around its close. */
const bars = (closes: number[]): BlbrBar[] => closes.map((c, i) => ({ time: i, open: c, high: c + 1, low: c - 1, close: c }));
const labels = (b: BlbrBar[]) => blbr(b).map((p) => (p.signal ? blbrLabel(p.signal) : null)).filter((l) => l !== null);

function reproducesTheSheet() {
  const points = blbr(sheet);
  expect(sheet.filter((b) => b.trend).length).toBe(65);
  sheet.forEach((b, i) => {
    const p = points[i];
    expect(p.signal ? blbrLabel(p.signal) : null, `label on bar ${i}`).toBe(b.trend);
    if (b.bull === null) {
      expect(p.bull).toBeNull();
      return;
    }
    expect(p.bull, `Bull on bar ${i}`).toBeCloseTo(b.bull, 6);
    expect(p.bear, `Bear on bar ${i}`).toBeCloseTo(b.bear!, 6);
    expect(p.bullPct, `Bull % on bar ${i}`).toBeCloseTo(b.bullPct!, 2);
    expect(p.bearPct, `Bear % on bar ${i}`).toBeCloseTo(b.bearPct!, 2);
  });
  // The newest bars (REQ-BLBR-007.A1): 13/05/2026 is Bl9; 14/05/2026 carries it, a bar old, with the same levels.
  const [prev, last] = points.slice(-2);
  expect(prev.signal && blbrLabel(prev.signal)).toBe("Bl9");
  expect([prev.bull, prev.bear]).toEqual([676.8, 639.2]);
  expect(last.signal).toBeNull();
  expect(last.latest).toEqual({ side: 1, count: 9, barsAgo: 1 });
  expect([last.bull, last.bear, last.bullPct]).toEqual([676.8, 639.2, 1.13]);
}

function aLoneCounterSignalKeepsTheSeries() {
  // 10 → 12 (Bl1) → 14 (Bl2, Bear 11) → 10 (Br1) → 16 (Bl3).
  expect(labels(bars([10, 12, 14, 10, 16]))).toEqual(["Bl1", "Bl2", "Br1", "Bl3"]);
}

function twoCounterSignalsFlipTheSeries() {
  // Bl1 Bl2 Bl3, then Br1 Br2 (BR active), then a BL is a counter-signal: Bl1.
  expect(labels(bars([10, 12, 14, 16, 12, 10, 15]))).toEqual(["Bl1", "Bl2", "Bl3", "Br1", "Br2", "Bl1"]);
}

function fewBarsGiveNothing() {
  expect(blbr([])).toEqual([]);
  const one = blbr(bars([10]));
  expect(one[0]).toEqual({ signal: null, latest: null, bull: null, bear: null, bullPct: null, bearPct: null });
  // Closes never outside the previous bar's range: no signal, no levels.
  expect(blbr(bars([10, 10.5, 10, 9.5, 10])).every((p) => !p.signal && p.bull === null)).toBe(true);
}

function theRandomSeriesMatchesTheKit() {
  // plugins/kit/src/blbr.rs checks the same digest of the same bars.
  expect(blbrDigest(blbr(randomBars(fixture.random.seed, fixture.random.bars)))).toEqual(fixture.random.digest);
}

function signedCountsReadAsLabels() {
  expect(labelOfSigned(9)).toBe("Bl9");
  expect(labelOfSigned(-2)).toBe("Br2");
  expect(labelOfSigned(null)).toBeNull();
  expect(labelOfSigned(0)).toBeNull();
}

describe("blbr", () => {
  it("gives the HINDZINC sheet's 65 labels and every Bull and Bear level (REQ-BLBR-001.A1)", reproducesTheSheet);
  it("keeps the series' count over a lone counter-signal (REQ-BLBR-001.A2)", aLoneCounterSignalKeepsTheSeries);
  it("makes two counter-signals in a row the active series (REQ-BLBR-001.A3)", twoCounterSignalsFlipTheSeries);
  it("gives no label and no levels without a signal (REQ-BLBR-001.A4)", fewBarsGiveNothing);
  it("gives the kit's values on 5 000 random bars (REQ-BLBR-001.A5)", theRandomSeriesMatchesTheKit);
  it("reads a signed count as a label", signedCountsReadAsLabels);
});
