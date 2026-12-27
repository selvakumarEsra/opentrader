/**
 * specs/upstream-sync.md REQ-UPS-018.A3: with a formula on the chart (NSE:TCS/NSE:INFY), the fork-only views of the
 * chart symbol (the Stock panel, Blbr) show their no-symbol state and ask nothing for a ticker of that name; the
 * company page opens only from a listing row (the India screener, the Markets dialog), never from the chart symbol.
 */
import { describe, expect, it } from "vitest";
import { singleStock } from "../spread-symbol";

const source = (glob: Record<string, string>) => Object.values(glob)[0] ?? "";
const STOCK_PANEL = source(import.meta.glob("../../window/right-rail/stock/StockPanel.tsx", { query: "?raw", import: "default", eager: true }) as Record<string, string>);
const BLBR_RECORDS = source(import.meta.glob("../../window/blbr/BlbrRecordsPanel.tsx", { query: "?raw", import: "default", eager: true }) as Record<string, string>);
const CHART_VIEW = source(import.meta.glob("../../window/chart/ChartView.tsx", { query: "?raw", import: "default", eager: true }) as Record<string, string>);
const OPENERS = import.meta.glob(["../../**/*.ts", "../../**/*.tsx", "!../../**/__tests__/**"], { query: "?raw", import: "default", eager: true }) as Record<string, string>;

describe("REQ-UPS-018.A3 a formula is no single stock", () => {
  it("the stock read of a formula is none; a listing's is itself", () => {
    expect(singleStock("NSE:TCS/NSE:INFY")).toBe("");
    expect(singleStock("nse:tcs/nse:infy")).toBe("");
    expect(singleStock("NSE:TCS-NSE:INFY")).toBe("");
    for (const s of ["NSE:BAJAJ-AUTO", "NSE:M&M", "NASDAQ:AAPL"]) expect(singleStock(s)).toBe(s);
    expect(singleStock(" nse:m&m ")).toBe("NSE:M&M");
    expect(singleStock(undefined)).toBe("");
  });

  it("the Stock panel reads the chart symbol as a single stock, and asks nothing without one", () => {
    expect(STOCK_PANEL).toMatch(/const symbol = \(\) => singleStock\(props\.symbol\);/);
    // Its reads and its live quote are all of symbol(); none of the raw chart symbol.
    expect(STOCK_PANEL.match(/props\.symbol/g)).toHaveLength(1);
    expect(STOCK_PANEL).toMatch(/if \(!sym\) return;/);
    expect(STOCK_PANEL).toMatch(/setSubscription\("stock-panel", symbol\(\) \? \[symbol\(\)\] : \[\]\)/);
  });

  it("Blbr's records and marks show nothing for a formula", () => {
    expect(BLBR_RECORDS).toMatch(/const stock = \(\) => singleStock\(props\.symbol\);/);
    expect(BLBR_RECORDS).toMatch(/\(stock\(\) && chartBars\(stock\(\), props\.interval\)\) \|\| \[\]/);
    expect(CHART_VIEW).toMatch(/if \(!singleStock\(fullSymbol\(\)\)\) \{[\s\S]{0,200}setBlbrLegend\(paneId, null\);/);
  });

  it("the company page opens from listing rows only", () => {
    const callers = Object.entries(OPENERS)
      .filter(([path, text]) => !path.endsWith("company-page.ts") && /openCompanyPage\(/.test(text))
      .map(([path]) => path.replace(/^(\.\.\/)+/, ""));
    expect(callers.sort()).toEqual(["window/markets/MarketsDialog.tsx", "window/screener/ScreenerPanel.tsx"]);
  });
});
