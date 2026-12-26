/*
 * Watchlist metric values of Indian symbols from the hub's India state (specs/india-hub-market.md REQ-INHUB-014) and
 * from a plugin's India table (specs/upstream-sync.md REQ-UPS-014.A2).
 */
import { describe, expect, it, vi } from "vitest";

const markets = vi.hoisted(() => ({ list: [] as { key: string; plugin: string; pluginName: string; market: string }[], noPlugins: false }));
vi.mock("../../bindings", () => ({
  commands: {
    pluginScreenerMarkets: async () => markets.list,
    pluginsStatus: async () => {
      // The browser version's server has no plugins (specs/web-build.md REQ-WEBB-023).
      if (markets.noPlugins) throw new Error("unknown command: plugins_status");
      return { plugins: [{ manifest: { id: "zerodha", exchange: "NSE", exchanges: ["BSE", "NFO"] } }] };
    },
  },
  events: {},
}));
vi.mock("../screener-api", () => ({ onScreenerUpdate: vi.fn(), screenerClose: vi.fn(), screenerOpen: vi.fn(), screenerScan: vi.fn() }));

const { metricRoute, readMarkets, takeRows } = await import("../watchlist-metrics");

const RVOL = "relative_volume_10d_calc";

describe("watchlist metrics of Indian symbols", () => {
  // REQ-INHUB-014.A1, A2: NSE:INFY reads India's row, the US INFY the US one; BSE:RELIANCE its own row.
  it("reads an Indian symbol from the hub's India state by its full ticker", async () => {
    markets.list = [{ key: "hub:IN", plugin: "hub", pluginName: "Market data hub", market: "IN" }];
    const by = await readMarkets();
    const of = (e: string) => by.get(e) ?? null;
    expect(metricRoute("NSE:INFY", of)).toEqual({ market: "hub:IN", key: "NSE:INFY" });
    expect(metricRoute("BSE:RELIANCE", of)).toEqual({ market: "hub:IN", key: "BSE:RELIANCE" });
    expect(metricRoute("NASDAQ:INFY", of)).toEqual({ market: "", key: "INFY" });
    const next: Record<string, Record<string, number | string>> = { [RVOL]: {} };
    takeRows(next, [RVOL], "hub:IN", [{ s: "NSE:INFY", d: [1.4] }, { s: "NSE:RELIANCE", d: [2.2] }]);
    takeRows(next, [RVOL], "", [{ s: "INFY", d: [0.9] }]);
    expect(next[RVOL]["hub:IN|NSE:INFY"]).toBe(1.4);
    expect(next[RVOL]["|INFY"]).toBe(0.9);
    expect(next[RVOL]["hub:IN|BSE:RELIANCE"]).toBeUndefined();
  });

  // REQ-WEBB-023: the browser version answers no plugins' status; its hub:IN still serves NSE and BSE rows.
  it("reads the hub's India market without the plugins' status (the browser version)", async () => {
    markets.list = [{ key: "hub:IN", plugin: "hub", pluginName: "Market data hub", market: "IN" }];
    markets.noPlugins = true;
    try {
      const by = await readMarkets();
      expect(metricRoute("NSE:INFY", (e) => by.get(e) ?? null)).toEqual({ market: "hub:IN", key: "NSE:INFY" });
    } finally {
      markets.noPlugins = false;
    }
  });

  // REQ-INHUB-014.A3: without the hub (no India market), NSE:INFY has no table: a dash.
  it("has no value for an Indian symbol while no India market is served", async () => {
    markets.list = [];
    const by = await readMarkets();
    expect(metricRoute("NSE:INFY", (e) => by.get(e) ?? null)).toBeNull();
  });

  // REQ-INHUB-014.A4: a symbol the state does not hold, a null value or a failed read leaves dashes, never a US value.
  it("leaves a dash for a row or a value the state does not hold", () => {
    const next: Record<string, Record<string, number | string>> = { [RVOL]: {}, "ADR": {} };
    takeRows(next, [RVOL, "ADR"], "hub:IN", [{ s: "NSE:INFY", d: [null, 2.1] }]);
    takeRows(next, [RVOL, "ADR"], "hub:IN", []);
    expect(next[RVOL]["hub:IN|NSE:INFY"]).toBeUndefined();
    expect(next.ADR["hub:IN|NSE:INFY"]).toBe(2.1);
    expect(next[RVOL]["|INFY"]).toBeUndefined();
  });

  // specs/upstream-sync.md REQ-UPS-014.A2: with the plugin serving India, its table's value, or a dash it lacks.
  it("reads NSE:RELIANCE from the plugin's India table", async () => {
    markets.list = [{ key: "zerodha:IN", plugin: "zerodha", pluginName: "Zerodha", market: "IN" }];
    const by = await readMarkets();
    expect(metricRoute("NSE:RELIANCE", (e) => by.get(e) ?? null)).toEqual({ market: "zerodha:IN", key: "NSE:RELIANCE" });
    const next: Record<string, Record<string, number | string>> = { SMA50: {}, "Perf.Y": {} };
    takeRows(next, ["SMA50", "Perf.Y"], "zerodha:IN", [{ s: "NSE:RELIANCE", d: [1450.5, null] }]);
    expect(next.SMA50["zerodha:IN|NSE:RELIANCE"]).toBe(1450.5);
    expect(next["Perf.Y"]["zerodha:IN|NSE:RELIANCE"]).toBeUndefined();
  });
});
