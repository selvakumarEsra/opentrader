// specs/upstream-sync.md REQ-UPS-017.A4: a script on no scale keeps the pane's margins (or the ones it declares over
// the series), and a `yloc.pane` label keeps its pane position through the app's run of the script.
import { describe, expect, it } from "vitest";
import type { IndicatorRegistryEntry } from "lightweight-charts-indicators";
import { executeScript, indicator, label, plot, close, eachBar, yloc, type ChartContext } from "oakscriptjs/script";
import { noScaleMargins } from "../indicator-layer";
import { drawnResult } from "../../../../backtester/oakscript";
import { intradaySeries } from "../../../../backtester/__tests__/synthetic";

const PANE = { top: 0.1, bottom: 0.08 };
const entry = (metadata: Record<string, unknown>) => ({ metadata }) as unknown as IndicatorRegistryEntry;

describe("REQ-UPS-017.A4 scripts on no scale and drawings on the pane", () => {
  it("a script declaring no margins keeps the pane's, over the series or in a pane", () => {
    expect(noScaleMargins(PANE, entry({ scale: "none" }), true)).toEqual(PANE);
    expect(noScaleMargins(PANE, entry({}), false)).toEqual(PANE);
  });

  it("declared margins apply over the series only, a side left out keeps the pane's", () => {
    expect(noScaleMargins(PANE, entry({ scale: "none", scaleMargins: { top: 0.75, bottom: 0 } }), true)).toEqual({ top: 0.75, bottom: 0 });
    expect(noScaleMargins(PANE, entry({ scale: "none", scaleMargins: { top: 0.75 } }), true)).toEqual({ top: 0.75, bottom: 0.08 });
    expect(noScaleMargins(PANE, entry({ scale: "none", scaleMargins: { top: 0.75, bottom: 0 } }), false)).toEqual(PANE);
  });

  it("a yloc.pane label reaches the drawings at its pane position (a percent of the pane's height)", () => {
    const chart: ChartContext = { timeframe: "5", timezone: "America/New_York", session: "0930-1600" };
    const body = () => {
      indicator("Pane label", { overlay: true });
      eachBar((c) => {
        if (c.i === 10) label.new(c.i, 80, "Top", { yloc: yloc.pane });
        if (c.i === 11) label.new(c.i, c.close, "At price");
      });
      plot(close, "Close");
    };
    const result = drawnResult(executeScript(body, intradaySeries().slice(0, 50), {}, chart)) as unknown as Record<string, unknown>;
    const labels = result.labels as Array<{ text: string; yloc: string; price: number }>;
    expect(labels.find((l) => l.text === "Top")).toMatchObject({ yloc: "pane", price: 80 });
    expect(labels.find((l) => l.text === "At price")?.yloc).toBe("price");
  });
});
