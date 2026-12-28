import { describe, expect, it, vi } from "vitest";

const T = 1_800_000_000_000;
// The app's reading: the gateway's time for other symbols, the hub's 4 s later for Indian ones.
vi.mock("../../bindings", () => ({
  commands: { serverClock: vi.fn(async () => ({ now: T, offset: 0, source: "gateway", india: { now: T + 4000, offset: 0, source: "hub" } })) },
  events: { serverClockChanged: { listen: vi.fn() } },
}));

// A window (the clock reads the app's only in one), not the desktop app's.
vi.stubGlobal("window", { setInterval: () => 0 });

import { serverClockOffset, serverNow } from "../server-clock";
import { clockLine, formatDiagnostics, type Diagnostics } from "../diagnostics";

describe("server clock per market", () => {
  // specs/india-hub-market.md REQ-INHUB-007.A4, specs/upstream-sync.md REQ-UPS-006.A4: an Indian symbol reads the
  // hub's time, a US symbol (or none) the gateway's.
  it("reads the hub's time for an Indian symbol and the gateway's for the others", async () => {
    serverNow();
    await vi.waitFor(() => expect(Math.abs(serverNow("NSE:RELIANCE") - serverNow("NASDAQ:AAPL") - 4000)).toBeLessThan(50));
    expect(Math.abs(serverNow("nse:nifty_50") - serverNow("NASDAQ:AAPL") - 4000)).toBeLessThan(50);
    expect(Math.abs(serverNow() - serverNow("AAPL"))).toBeLessThan(50);
    expect(Math.abs(serverClockOffset("NSE:RELIANCE") - serverClockOffset() - 4000)).toBeLessThan(50);
  });

  // REQ-INHUB-007.A1: Diagnostics names the hub as the Indian symbols' source.
  it("tells the Indian symbols' clock in Diagnostics", () => {
    expect(clockLine({ offsetMs: 300_000, source: "hub" })).toBe("300.0 s behind the server (hub)");
    const d = { indiaClock: { offsetMs: 300_000, source: "hub" } } as unknown as Diagnostics;
    expect(formatDiagnostics({ ...minimal(), ...d })).toContain("- Clock of Indian symbols: 300.0 s behind the server (hub)");
  });
});

function minimal(): Diagnostics {
  return {
    app: { version: "1", desktop: true },
    system: null,
    browser: "",
    window: { width: 1, height: 1, scaling: 100, screenWidth: 1, screenHeight: 1, zoom: 100 },
    language: "en",
    tabs: { count: 0, layout: "", charts: 0 },
    charts: [],
    replay: { on: false },
    plugins: [],
    errors: [],
    at: 0,
  } as unknown as Diagnostics;
}
