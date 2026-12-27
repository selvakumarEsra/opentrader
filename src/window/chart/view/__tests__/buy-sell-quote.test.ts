import { describe, expect, it } from "vitest";
import { buySellQuote } from "../buy-sell-quote";

describe("Buy / Sell buttons' quote", () => {
  // specs/india-hub-market.md REQ-INHUB-008.A1: the hub's bid and ask, a spread of 0.1.
  it("shows a hub symbol's bid and ask when no broker quotes it", () => {
    const q = buySellQuote("NSE:RELIANCE", null, { bid: 100.5, ask: 100.6 });
    expect(q).toEqual({ bid: 100.5, ask: 100.6 });
    expect(q!.ask - q!.bid).toBeCloseTo(0.1, 9);
  });

  // REQ-INHUB-008.A4: a connected broker's quote wins.
  it("shows the broker's quote over the hub's", () => {
    expect(buySellQuote("NSE:RELIANCE", { symbol: "nse:reliance", bid: 100.4, ask: 100.7 }, { bid: 100.5, ask: 100.6 })).toEqual({ bid: 100.4, ask: 100.7 });
    // A broker quote of another symbol is not this chart's.
    expect(buySellQuote("NSE:RELIANCE", { symbol: "NSE:TCS", bid: 1, ask: 2 }, { bid: 100.5, ask: 100.6 })).toEqual({ bid: 100.5, ask: 100.6 });
  });

  // REQ-INHUB-008.A3: an empty side gives no spread, never one from the last price.
  it("gives no spread for an empty side", () => {
    expect(buySellQuote("NSE:RELIANCE", null, { bid: 100.5, ask: null })).toBeNull();
    expect(buySellQuote("NSE:RELIANCE", null, { bid: 100.5, ask: 0 })).toBeNull();
    expect(buySellQuote("NSE:RELIANCE", null, undefined)).toBeNull();
  });

  it("keeps the broker-only rule for other symbols", () => {
    expect(buySellQuote("NASDAQ:AAPL", null, { bid: 10, ask: 10.1 })).toBeNull();
  });
});
