import { describe, expect, it, vi } from "vitest";

// The charts' bid and ask: the newest quote of each symbol, a side left out keeps its last value.
vi.mock("../../bindings", () => ({ events: { chartQuote: { listen: vi.fn() }, marketTier: { listen: vi.fn() } } }));
vi.mock("../datafeed-live", () => ({ onChartQuote: vi.fn(async () => () => {}) }));

import { bidAskFor, takeQuote } from "../bid-ask";

describe("bid and ask", () => {
  it("keeps the newest quote; an older one (a snapshot behind the stream) does not replace it", () => {
    takeQuote("nasdaq:aapl", { time: 2000, bid: 10, ask: 10.1 });
    expect(bidAskFor("NASDAQ:AAPL")).toEqual({ time: 2000, bid: 10, ask: 10.1 });
    takeQuote("NASDAQ:AAPL", { time: 1000, bid: 9, ask: 9.1 });
    expect(bidAskFor("NASDAQ:AAPL")?.bid).toBe(10);
    // A quote of one side keeps the other's.
    takeQuote("NASDAQ:AAPL", { time: 3000, bid: null, ask: 10.2 });
    expect(bidAskFor("NASDAQ:AAPL")).toEqual({ time: 3000, bid: 10, ask: 10.2 });
    expect(bidAskFor("NASDAQ:MSFT")).toBeUndefined();
  });

  // specs/india-hub-market.md REQ-INHUB-008.A1, A3: the hub's quote sends an empty side as 0: no Ask line, the Bid stays.
  it("clears a side the hub's quote leaves empty", () => {
    takeQuote("NSE:RELIANCE", { time: 1000, bid: 100.5, ask: 100.6 });
    expect(bidAskFor("NSE:RELIANCE")).toEqual({ time: 1000, bid: 100.5, ask: 100.6 });
    takeQuote("NSE:RELIANCE", { time: 2000, bid: 100.5, ask: 0 });
    expect(bidAskFor("NSE:RELIANCE")).toEqual({ time: 2000, bid: 100.5, ask: null });
    takeQuote("NSE:RELIANCE", { time: 3000, bid: 0, ask: 0 });
    expect(bidAskFor("NSE:RELIANCE")).toEqual({ time: 3000, bid: null, ask: null });
  });
});
