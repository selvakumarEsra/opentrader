import { describe, expect, it } from "vitest";
import type { Bar } from "oakscriptjs";
import { studyJobKey } from "../indicator-layer";
import { chartContextKey } from "../symbol-requests";

// specs/upstream-sync.md REQ-UPS-005: the server clock's `now` is in the chart context, but out of the run keys.
const bars = [
  { time: 1, open: 1, high: 2, low: 0.5, close: 1.5, volume: 10 },
  { time: 2, open: 1.5, high: 2.5, low: 1, close: 2, volume: 20 },
] as unknown as Bar[];
const chart = { tickerid: "NSE:TCS", timeframe: "5", sessionType: "regular", now: 1_795_000_000_000 };

describe("REQ-UPS-005 run keys without the clock", () => {
  it("REQ-UPS-005.A1 contexts that differ only in now give the same study job key and script run key", () => {
    const later = { ...chart, now: chart.now + 60_000 };
    expect(studyJobKey(bars, "{}", later)).toBe(studyJobKey(bars, "{}", chart));
    expect(chartContextKey(later)).toBe(chartContextKey(chart));
  });

  it("REQ-UPS-005.A1 a context of another symbol, interval or session gives another key", () => {
    for (const other of [{ tickerid: "NSE:INFY" }, { timeframe: "15" }, { sessionType: "extended" }]) {
      const changed = { ...chart, ...other };
      expect(studyJobKey(bars, "{}", changed)).not.toBe(studyJobKey(bars, "{}", chart));
      expect(chartContextKey(changed)).not.toBe(chartContextKey(chart));
    }
  });
});
