/* The hub tier a window reads at start and follows (specs/hub-live-stream.md REQ-HLS-005). */
import { describe, expect, it, vi } from "vitest";

const h = vi.hoisted(() => ({ tier: "realtime", listener: null as ((e: { payload: { tier: string } }) => void) | null }));
vi.mock("../../../bindings", () => ({
  commands: { hubLiveTier: async () => h.tier },
  events: { hubLiveTier: { listen: async (fn: (e: { payload: { tier: string } }) => void) => ((h.listener = fn), () => {}) } },
}));
vi.mock("../session", () => ({ hubBaseUrl: () => "https://hub.example", isHubWeb: () => false }));

import { hubTier, initHubTier, isHubSymbol } from "../live";

describe("the hub tier", () => {
  it("is read when a window starts, without waiting for an event (A1), then follows the events (A3)", async () => {
    expect(hubTier()).toBe("polled");
    initHubTier();
    await vi.waitFor(() => expect(hubTier()).toBe("realtime"));
    h.listener!({ payload: { tier: "polled" } });
    expect(hubTier()).toBe("polled");
  });

  it("belongs to the Indian exchanges' symbols only (A4)", () => {
    expect(isHubSymbol("NSE:RELIANCE")).toBe(true);
    expect(isHubSymbol("bse:reliance")).toBe(true);
    expect(isHubSymbol("NASDAQ:AAPL")).toBe(false);
    expect(isHubSymbol("RELIANCE")).toBe(false);
    expect(isHubSymbol(null)).toBe(false);
  });
});
