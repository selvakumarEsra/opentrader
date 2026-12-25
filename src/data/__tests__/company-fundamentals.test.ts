import { describe, expect, it } from "vitest";
import type { HubFundamentals } from "../../bindings";
import {
  annualResults,
  balanceSheet,
  cashFlow,
  companyOf,
  defaultBasis,
  monthEndFrom,
  periodWindow,
  priceHistory,
  quarterlyResults,
  ratios,
  statementsOf,
  storedBases,
  summaryFigures,
  type Table,
} from "../company-fundamentals";
import { SAPTAK } from "./fixtures/company-saptak";

const row = (t: Table, label: string) => {
  const r = t.rows.find((x) => x.label === label);
  if (!r) throw new Error(`no row ${label}`);
  return r.values;
};
const round = (v: (number | null)[], d = 2) => v.map((x) => (x === null ? null : Number(x.toFixed(d))));

const s = statementsOf(SAPTAK, "consolidated");

describe("periods", () => {
  it("steps by month ends", () => {
    expect(monthEndFrom("2026-03-31", -3)).toBe("2025-12-31");
    expect(monthEndFrom("2024-03-31", -1)).toBe("2024-02-29");
    expect(periodWindow("2026-09-30", 4, 3)).toEqual(["2025-12-31", "2026-03-31", "2026-06-30", "2026-09-30"]);
  });
});

// specs/fundamentals-view.md REQ-FUND-VIEW-004.A1
describe("summary tiles", () => {
  it("match the design's sample", () => {
    const f = summaryFigures(companyOf(SAPTAK, "consolidated"), s);
    expect(f.marketCap).toBe(10.02);
    expect(f.currentPrice).toBe(32.62);
    expect(f.faceValue).toBe(10);
    expect(f.pe).toBeNull();
    expect(f.ttmNetProfit?.toFixed(2)).toBe("-0.29");
    expect(f.balanceYear).toBe("2026-03-31");
    expect(f.netWorth?.toFixed(2)).toBe("-1.51");
    expect(f.borrowings).toBe(2.65);
    expect(f.cashAndBank).toBe(0.25);
  });

  // REQ-FUND-VIEW-004.A3: a missing market cap is missing, and so is P/E.
  it("keeps a missing value missing", () => {
    const data: HubFundamentals = { ...SAPTAK, companies: [{ ...SAPTAK.companies[0], market_cap: null }] };
    const f = summaryFigures(companyOf(data, "consolidated"), s);
    expect(f.marketCap).toBeNull();
    expect(f.pe).toBeNull();
  });

  // REQ-FUND-VIEW-004.A2
  it("P/E is market cap over a positive TTM profit", () => {
    const q = SAPTAK.financials.consolidated.results_quarterly.map((v) => (v.item === "net_profit" ? { ...v, value: 0.5 } : v));
    const data: HubFundamentals = { ...SAPTAK, financials: { consolidated: { ...SAPTAK.financials.consolidated, results_quarterly: q } } };
    const f = summaryFigures(companyOf(data, "consolidated"), statementsOf(data, "consolidated"));
    expect(f.pe).toBeCloseTo(10.02 / 2);
  });
});

// REQ-FUND-VIEW-005
describe("derived lines", () => {
  const pl = annualResults(s);

  it("A1: the Mar 2018 line and the TTM column", () => {
    const i = pl.periods.indexOf("2018-03-31");
    expect(round(row(pl, "Sales"))[i]).toBe(1.33);
    expect(round(row(pl, "Expenses"))[i]).toBe(1.22);
    expect(round(row(pl, "Operating Profit"))[i]).toBe(0.11);
    expect(Math.round(row(pl, "OPM %")[i]! * 100)).toBe(8);
    const t = pl.periods.indexOf("TTM");
    expect(t).toBe(10);
    expect(round(row(pl, "Expenses"))[t]).toBe(0.29);
    expect(round(row(pl, "Operating Profit"))[t]).toBe(-0.29);
    expect(row(pl, "OPM %")[t]).toBeNull(); // Sales 0.00
    expect(row(pl, "OPM %")[pl.periods.indexOf("2026-03-31")]).toBeNull(); // Sales -0.06
    expect(row(pl, "Dividend Payout %")[t]).toBeNull();
  });

  it("A2: a missing input leaves the derived value missing", () => {
    const noDiv = SAPTAK.financials.consolidated.results_annual.filter((v) => !(v.item === "dividend_amount" && v.period_end === "2018-03-31"));
    const data: HubFundamentals = { ...SAPTAK, financials: { consolidated: { ...SAPTAK.financials.consolidated, results_annual: noDiv } } };
    const t = annualResults(statementsOf(data, "consolidated"));
    expect(row(t, "Dividend Payout %")[t.periods.indexOf("2018-03-31")]).toBeNull();
    expect(row(t, "Dividend Payout %")[t.periods.indexOf("2019-03-31")]).toBe(0);
  });

  it("A3: fewer than 4 quarters stored gives no TTM", () => {
    const q = SAPTAK.financials.consolidated.results_quarterly.filter((v) => v.period_end >= "2026-03-31");
    const data: HubFundamentals = { ...SAPTAK, financials: { consolidated: { ...SAPTAK.financials.consolidated, results_quarterly: q } } };
    const t = annualResults(statementsOf(data, "consolidated"));
    for (const r of t.rows) expect(r.values[10]).toBeNull();
  });

  it("A4: Operating Profit is Sales less Expenses every year", () => {
    const sales = row(pl, "Sales"), exp = row(pl, "Expenses"), op = row(pl, "Operating Profit");
    for (let i = 0; i < 10; i++) expect(op[i]).toBeCloseTo(sales[i]! - exp[i]!, 6);
  });

  it("Expenses subtract the change in inventory", () => {
    const extra = [
      { item: "raw_material_cost", period_end: "2026-03-31", value: 5, unit: "inr_crore" },
      { item: "change_in_inventory", period_end: "2026-03-31", value: 1, unit: "inr_crore" },
    ];
    const data: HubFundamentals = {
      ...SAPTAK,
      financials: { consolidated: { ...SAPTAK.financials.consolidated, results_annual: [...SAPTAK.financials.consolidated.results_annual, ...extra] } },
    };
    const t = annualResults(statementsOf(data, "consolidated"));
    expect(round(row(t, "Expenses"))[9]).toBe(4.24);
  });
});

// REQ-FUND-VIEW-006
describe("tables", () => {
  it("A1: the quarters run Jun 2024 … Sep 2026, the first three empty", () => {
    const q = quarterlyResults(s);
    expect(q.periods[0]).toBe("2024-06-30");
    expect(q.periods[9]).toBe("2026-09-30");
    for (const r of q.rows) for (const i of [0, 1, 2]) expect(r.values[i]).toBeNull();
    expect(round(row(q, "Expenses"))[3]).toBe(0.08);
  });

  it("balance sheet, cash flow and ratios follow the design", () => {
    const bs = balanceSheet(s);
    expect(bs.periods[0]).toBe("2017-03-31");
    expect(row(bs, "Equity Capital")[9]).toBe(1.07);
    expect(row(cashFlow(s), "Net Cash Flow")[9]).toBe(0.24);
    const r = ratios(s);
    expect(round(row(r, "Debtor Days"), 0)).toEqual([319, 332, 104, null, 365, 639, 319, null, null, null]);
    expect(row(r, "Year-end price (₹)")[0]).toBeNull();
  });
});

// REQ-FUND-VIEW-007.A1
it("price history has the 9 year-end prices", () => {
  const p = priceHistory(s);
  expect(p.length).toBe(9);
  expect(p[0]).toEqual({ period: "2018-03-31", price: 14.87 });
  expect(p[8]).toEqual({ period: "2026-03-31", price: 44.03 });
});

// REQ-FUND-VIEW-009
describe("basis", () => {
  it("A1: opens on consolidated when both are stored", () => {
    const both: HubFundamentals = {
      ...SAPTAK,
      companies: [...SAPTAK.companies, { ...SAPTAK.companies[0], basis: "standalone" }],
      financials: { ...SAPTAK.financials, standalone: SAPTAK.financials.consolidated },
    };
    expect(storedBases(both)).toEqual(["consolidated", "standalone"]);
    expect(defaultBasis(both)).toBe("consolidated");
  });

  it("A2: opens on standalone when only it is stored", () => {
    const only: HubFundamentals = {
      ...SAPTAK,
      companies: [{ ...SAPTAK.companies[0], basis: "standalone" }],
      financials: { standalone: SAPTAK.financials.consolidated },
    };
    expect(storedBases(only)).toEqual(["standalone"]);
    expect(defaultBasis(only)).toBe("standalone");
  });
});

it("writes a value rounding to zero as 0, never -0", async () => {
  const { cellText } = await import("../company-page");
  expect(cellText(-0.0001, "percent")).toBe("0%");
  expect(cellText(-0.001, "money")).toBe("0.00");
  expect(cellText(-0.29, "money")).toBe("-0.29");
});
