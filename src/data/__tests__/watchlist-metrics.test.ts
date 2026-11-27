/*
 * The table a watchlist metric value comes from (specs/upstream-sync.md REQ-UPS-014).
 */
import { describe, expect, it, vi } from "vitest";

vi.mock("../../bindings", () => ({ commands: {}, events: {} }));
vi.mock("../screener-api", () => ({ onScreenerUpdate: vi.fn(), screenerClose: vi.fn(), screenerOpen: vi.fn(), screenerScan: vi.fn() }));

const { metricRoute } = await import("../watchlist-metrics");

const india = (exchange: string) => (exchange === "NSE" || exchange === "BSE" ? "zerodha:IN" : null);
const none = () => null;

describe("REQ-UPS-014 metric values by full symbol", () => {
  it("REQ-UPS-014.A1 NSE:INFY never reads the US row of INFY", () => {
    expect(metricRoute("NYSE:INFY", india)).toEqual({ market: "", key: "INFY" });
    expect(metricRoute("NSE:INFY", india)).toEqual({ market: "zerodha:IN", key: "NSE:INFY" });
    expect(metricRoute("NSE:INFY", none)).toBeNull();
  });
  it("REQ-UPS-014.A3 a symbol no screener market serves, a formula or a future has no table", () => {
    expect(metricRoute("NSE:RELIANCE", none)).toBeNull();
    expect(metricRoute("NASDAQ:AAPL/NASDAQ:MSFT", india)).toBeNull();
    expect(metricRoute("CME:ES1!", india)).toBeNull();
  });
  it("REQ-UPS-014.A4 a US listing reads the US table by its ticker", () => {
    expect(metricRoute("NASDAQ:AAPL", none)).toEqual({ market: "", key: "AAPL" });
    expect(metricRoute("aapl", none)).toEqual({ market: "", key: "AAPL" });
  });
});
