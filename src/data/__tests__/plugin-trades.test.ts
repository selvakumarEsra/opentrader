import { describe, expect, it, vi } from "vitest";
import type { SymbolSession } from "../../bindings";

// A data plugin's quotes made into the forming seconds bar (#421; the fork's quote batch joins one second's, REQ-UPS-002).
const mocks = vi.hoisted(() => ({ getSymbolSession: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}), emit: vi.fn() }));
vi.mock("../../bindings", () => ({ commands: { getSymbolSession: mocks.getSymbolSession } }));
vi.mock("../kv", () => ({ getItem: () => null, setItem: () => undefined, removeItem: () => undefined, onExternalChange: () => () => undefined }));

import { bucketPluginTrade } from "../datafeed";
import type { PluginTrade } from "../datafeed-live";
import { symbolSessions } from "../session";

const US: SymbolSession = {
  barOrigin: null,
  timezone: "America/New_York",
  session: "0930-1600",
  subsessions: [
    { id: "regular", description: "Regular", session: "0930-1600", corrections: "" },
    { id: "extended", description: "Extended", session: "0400-2000", corrections: "" },
  ],
  holidays: "",
  corrections: "",
  pricescale: 100,
  minmov: 1,
  variableTickSize: "",
  intervals: [],
};
// A data plugin's symbol that serves 5-second and 1-minute bars.
const PLUGIN = "NFO:NIFTY1!";
mocks.getSymbolSession.mockImplementation(async (symbol: string) => ({ status: "ok", data: symbol === PLUGIN ? { ...US, intervals: ["5S", "1"] } : US }));

// Wed 25/11/2026, New York = UTC-5.
const at = (h: number, m: number, s = 0) => Date.UTC(2026, 10, 25, h, m, s) / 1000;

describe("bucketPluginTrade", () => {
  const quote = (time: number): PluginTrade => ({ symbol: PLUGIN, time, price: 11, open: 11, high: 11, low: 11, volume: 40 });

  it("puts a plugin's quote into the forming seconds bar, adding its volume (#421)", async () => {
    await symbolSessions(PLUGIN);
    expect(bucketPluginTrade("5S", quote(at(15, 0, 7)))).toEqual({ time: at(15, 0, 5), open: 11, high: 11, low: 11, close: 11, volume: 40, volumeIsIncrement: true });
    expect(bucketPluginTrade("15S", quote(at(15, 0, 29)))?.time).toBe(at(15, 0, 15));
  });

  it("takes the range of one second's quotes sent together (REQ-UPS-002)", async () => {
    await symbolSessions(PLUGIN);
    const joined = { ...quote(at(15, 0, 7)), open: 10, high: 12, low: 9, price: 11 };
    expect(bucketPluginTrade("5S", joined)).toMatchObject({ open: 10, high: 12, low: 9, close: 11 });
  });

  it("leaves the minute and daily bars to the plugin's bars, and an interval it can't build", async () => {
    await symbolSessions(PLUGIN);
    for (const tf of ["1", "5", "1D"]) expect(bucketPluginTrade(tf, quote(at(15, 0)))).toBeNull();
    expect(bucketPluginTrade("1S", quote(at(15, 0)))).toBeNull();
  });

  it("leaves pre- and post-market out of a regular-session chart", async () => {
    await symbolSessions(PLUGIN);
    expect(bucketPluginTrade("5S", quote(at(13, 0)), "RTH")).toBeNull();
    expect(bucketPluginTrade("5S", quote(at(13, 0)), "ETH")?.time).toBe(at(13, 0));
  });
});
