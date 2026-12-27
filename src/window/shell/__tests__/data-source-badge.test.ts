/* The title bar's data badge (specs/data-source-badge.md REQ-DATA-BADGE-001). */
import { describe, expect, it, vi } from "vitest";

const served = vi.hoisted(() => new Map<string, string[]>());
vi.mock("../../../data/session/symbol-sessions", () => ({
  cachedSymbolSessions: (s: string) => (served.has(s) ? { intervals: served.get(s) } : null),
}));

import { chartFromPlugin, dataBadge, servedByPlugin } from "../data-source-badge";

const base = { plugin: false, paid: false, realtimeActive: false, realtimeElsewhere: false };

describe("the data badge", () => {
  it("names a data plugin as the source, with no delay of the app's own (A1, A2)", () => {
    expect(dataBadge({ ...base, plugin: true })).toEqual({ label: "Plugin data", tip: "This chart's data comes from a data plugin; any delay is the plugin's.", realtime: false });
    const paid = dataBadge({ ...base, plugin: true, paid: true, realtimeActive: true });
    expect(paid.label).toBe("Plugin data");
    expect(paid.realtime).toBe(false);
    expect(paid.tip).toMatch(/Click/);
  });

  it("is as before for the app's own data (A3)", () => {
    expect(dataBadge(base).label).toBe("Delayed 15 min");
    expect(dataBadge({ ...base, paid: true }).tip).toBe("Market data is delayed by 15 minutes. Click for real-time data.");
    expect(dataBadge({ ...base, paid: true, realtimeActive: true })).toMatchObject({ label: "Real-time", realtime: true });
    expect(dataBadge({ ...base, paid: true, realtimeElsewhere: true }).label).toBe("Real-time elsewhere");
  });

  it("takes a symbol as a plugin's once its sessions list served intervals (A3)", () => {
    served.set("HK:00700", ["1", "D"]);
    served.set("NASDAQ:AAPL", []);
    expect(servedByPlugin("HK:00700")).toBe(true);
    expect(servedByPlugin("NASDAQ:AAPL")).toBe(false);
    expect(servedByPlugin("NYSE:IBM")).toBe(false); // not resolved yet
    expect(servedByPlugin(null)).toBe(false);
  });

  // specs/hub-live-stream.md REQ-HLS-005
  it("shows a hub symbol's tier: real-time, or polled, never delayed (REQ-HLS-005.A1, A2, A3)", () => {
    expect(dataBadge({ ...base, hub: "realtime" })).toMatchObject({ label: "Real-time", realtime: true });
    for (const paid of [false, true]) {
      const polled = dataBadge({ ...base, paid, hub: "polled" });
      expect(polled).toMatchObject({ label: "Polled (not live)", realtime: false });
      expect(polled.label).not.toBe("Delayed 15 min");
    }
    // while the first real-time session is being made: no tier
    expect(dataBadge({ ...base, hub: "connecting" }).label).toBe("");
  });

  it("keeps the app's own badge for a symbol that is not the hub's, whatever the hub tier (REQ-HLS-005.A4)", () => {
    expect(dataBadge({ ...base, hub: null }).label).toBe("Delayed 15 min");
    expect(dataBadge({ ...base, paid: true, realtimeActive: true, hub: null })).toMatchObject({ label: "Real-time", realtime: true });
    // a data plugin's symbol stays the plugin's
    expect(dataBadge({ ...base, plugin: true, hub: "realtime" }).label).toBe("Plugin data");
  });

  // specs/hub-live-stream.md REQ-HLS-005: a hub symbol's session lists its intervals, which is no plugin's.
  it("shows the hub tier for a hub symbol whose exchange no plugin owns", () => {
    expect(chartFromPlugin({ sessionIntervals: true, hubSymbol: true, pluginOwnsExchange: false })).toBe(false);
    expect(chartFromPlugin({ sessionIntervals: true, hubSymbol: true, pluginOwnsExchange: true })).toBe(true);
    expect(chartFromPlugin({ sessionIntervals: true, hubSymbol: false, pluginOwnsExchange: false })).toBe(true);
    expect(chartFromPlugin({ sessionIntervals: false, hubSymbol: false, pluginOwnsExchange: false })).toBe(false);
    expect(dataBadge({ ...base, hub: "polled" }).label).toBe("Polled (not live)");
  });
});
