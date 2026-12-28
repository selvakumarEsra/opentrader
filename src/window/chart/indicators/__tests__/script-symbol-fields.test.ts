import { describe, expect, it, vi } from "vitest";

const infos: Record<string, object> = {
  "NASDAQ:AAPL": { name: "Apple Inc.", symbolType: "stock", currency: "USD", sector: "Manufacturing", industry: "ELECTRONIC COMPUTERS", totalEmployees: 167000, sharesOutstanding: 14.5e9 },
  "NFO:NIFTY1!": { name: "NIFTY continuous", symbolType: "futures", currency: "INR", currentContract: "NIFTY26DECFUT", root: "NIFTY", country: "IN" },
  "NFO:NIFTY26DECFUT": { name: "NIFTY Dec", symbolType: "futures", currency: "INR", expiration: "2026-12-29" },
  "MT5:EURUSD": { name: "Euro vs US Dollar", symbolType: "forex", currency: "USD" },
  // The hub's details (specs/india-hub-market.md REQ-INHUB-009), and a plugin's (REQ-UPS-017.A1).
  "NSE:RELIANCE": { name: "RELIANCE INDUSTRIES LTD", symbolType: "stock", currency: "INR", country: "IN", isin: "INE002A01018", sector: "Oil Gas & Consumable Fuels", industry: "Refineries", sharesOutstanding: 13.5e9, root: null, expiration: null },
  "NFO:NIFTY26JANFUT": { name: "NIFTY JAN FUT", symbolType: "futures", currency: "INR", country: "IN", isin: null, sector: null, root: "NIFTY", expiration: "2027-01-26" },
  "BSE:NOSECTOR": { name: "NO SECTOR LTD", symbolType: "stock", currency: "INR", country: "IN", isin: "INE000000001", sector: null, industry: null, sharesOutstanding: null },
  "NSE:NIFTY_50": { name: "NIFTY 50", symbolType: "index", currency: "INR", country: "IN" },
};
const plugin = { timeZone: "Asia/Kolkata", regularScript: { session: "0915-1530", corrections: "", holidays: "", barOrigin: null }, intervals: ["1D"] };
const server = { ...plugin, timeZone: "America/New_York", intervals: [] };

vi.mock("../../../../data/datafeed", () => ({
  getTickerInfo: async (s: string) => {
    if (s === "NSE:FAILING") throw new Error("details: hub answered HTTP 503");
    return infos[s];
  },
  isLocalSymbol: (s: string) => s.startsWith("LOCAL:"),
}));
vi.mock("../../../../data/session", () => ({
  cachedSymbolSessions: (s: string) => (s.startsWith("NASDAQ:") ? server : plugin),
}));

import { scriptSymbolFields, symbolDetailsLoaded } from "../script-chart";

async function fields(symbol: string) {
  await symbolDetailsLoaded(symbol);
  return scriptSymbolFields(symbol);
}

describe("scriptSymbolFields (#414)", () => {
  it("a server symbol: a US company; what it has no source for is left out", async () => {
    const f = await fields("NASDAQ:AAPL");
    expect(f).toMatchObject({
      description: "Apple Inc.", country: "US", volumetype: "n/a", basecurrency: null, currentContract: null, expirationDate: null,
      sector: "Manufacturing", industry: "Electronic Computers", employees: 167000, sharesOutstandingTotal: 14.5e9,
    });
    expect("isin" in f || "targetPrice" in f || "shareholders" in f).toBe(false);
  });

  it("a plugin's futures: root, contract, expiration at its session's open; no company figures", async () => {
    const c = await fields("NFO:NIFTY1!");
    expect(c).toMatchObject({ root: "NIFTY", currentContract: "NIFTY26DECFUT", expirationDate: null, country: "IN", sector: null, isin: null, targetPrice: null });
    const d = await fields("NFO:NIFTY26DECFUT");
    // 09:15 in Kolkata on 29/12/2026
    expect(d.expirationDate).toBe(Date.parse("2026-12-29T03:45Z"));
    expect(d.currentContract).toBeNull();
  });

  it("a plugin's forex pair: its base currency from the ticker, no country", async () => {
    expect(await fields("MT5:EURUSD")).toMatchObject({ basecurrency: "EUR", country: null, volumetype: "n/a" });
  });

  // specs/india-hub-market.md REQ-INHUB-009.A1: the hub's ISIN, country and time zone.
  it("an Indian listing of the hub: its ISIN, India, India time", async () => {
    const f = await fields("NSE:RELIANCE");
    expect(f).toMatchObject({ isin: "INE002A01018", country: "IN", currency: "INR", sector: "Oil Gas & Consumable Fuels", sharesOutstandingTotal: 13.5e9, root: null, expirationDate: null });
  });

  // REQ-INHUB-009.A2: a NIFTY future's root and expiry.
  it("an NFO future of the hub: its root and its expiry", async () => {
    const f = await fields("NFO:NIFTY26JANFUT");
    expect(f.root).toBe("NIFTY");
    expect(f.expirationDate).toBe(Date.parse("2027-01-26T03:45Z"));
  });

  // REQ-INHUB-009.A3, A4: a null field, and every field of a failed lookup, read na (null), never left out.
  it("a null field, or details that failed, read na", async () => {
    const f = await fields("BSE:NOSECTOR");
    expect(f).toMatchObject({ sector: null, industry: null, sharesOutstandingTotal: null, isin: "INE000000001" });
    const failed = await fields("NSE:FAILING");
    for (const k of ["isin", "sector", "industry", "sharesOutstandingTotal", "root", "expirationDate"] as const) expect(failed[k], k).toBeNull();
    expect(failed).toMatchObject({ country: "IN", currency: "INR" });
  });

  // specs/upstream-sync.md REQ-UPS-017.A1: a plugin symbol's ISIN and sector; a type with no sector reads na.
  it("a plugin symbol's ISIN and sector; an index has none", async () => {
    expect(await fields("NSE:RELIANCE")).toMatchObject({ isin: "INE002A01018", sector: "Oil Gas & Consumable Fuels" });
    expect((await fields("NSE:NIFTY_50")).sector).toBeNull();
  });
});
