/*
 * The Company page's statement tables against the hub's own payloads (specs/fundamentals-view.md REQ-FUND-005).
 * The tables are read as the page shows them: the header, each row's label and each cell's text.
 */
import { describe, expect, it } from "vitest";
import { createRoot } from "solid-js";
import { annualRows, priceBasis, pricePoints, basisText, cellText, quarterlyRows, ratio, ratioRows, statementTables, summaryText, summaryValues, switchText, type StatementTableModel } from "../derive";
import { createStatementBasis } from "../statement-basis";
import type { CompanyFundamentals } from "../types";
import { bothBases } from "./fixtures/both-bases";
import { polycab } from "./fixtures/polycab";
import { saptak } from "./fixtures/saptak";

/** The text a table shows for a row at a column header. */
function shown(t: StatementTableModel, label: string, header: string): string {
  const row = t.rows.find((r) => r.label === label);
  const col = t.headers.indexOf(header);
  if (!row || col < 0) throw new Error(`no ${label} at ${header} in ${t.title}`);
  return cellText(row.values[col], row.kind);
}

const standaloneOnly: CompanyFundamentals = saptak;

function reqFund005A1() {
  const pl = annualRows(saptak, "standalone");
  expect(pl.headers[0]).toBe("Mar 2017");
  expect(pl.headers[pl.headers.length - 1]).toBe("TTM");
  expect(shown(pl, "Sales", "Mar 2018")).toBe("1.33");
  expect(shown(pl, "Expenses", "Mar 2018")).toBe("1.22");
  expect(shown(pl, "Operating Profit", "Mar 2018")).toBe("0.11");
  expect(shown(pl, "OPM %", "Mar 2018")).toBe("8%");
  expect(shown(pl, "Expenses", "TTM")).toBe("0.29");
  expect(shown(pl, "Net Profit", "TTM")).toBe("-0.29");
  expect(shown(pl, "Sales", "Mar 2026")).toBe("-0.06");
  expect(shown(pl, "OPM %", "Mar 2026")).toBe("—");
  expect(pl.rows.filter((r) => r.total).map((r) => r.label)).toEqual(["Operating Profit", "Net Profit"]);
}

function reqFund005A2() {
  const ratios = ratioRows(saptak, "standalone");
  expect(shown(ratios, "Debtor Days", "Mar 2017")).toBe("319");
  expect(shown(ratios, "Debtor Days", "Mar 2020")).toBe("—");
}

function reqFund005A3() {
  expect(shown(annualRows(polycab, "consolidated"), "Sales", "Mar 2026")).toBe("28,883.79");
  const quarters = quarterlyRows(polycab, "consolidated");
  expect(quarters.headers).toHaveLength(10);
  expect(quarters.headers[9]).toBe("Sep 2026");
  expect(shown(quarters, "Sales", "Sep 2026")).toBe("9,898.90");
}

function reqFund005A4() {
  createRoot((dispose) => {
    const only = createStatementBasis(() => standaloneOnly);
    expect(only.basis()).toBe("standalone");
    expect(basisText(only.basis())).toBe("Standalone Figures in Rs. Crores");
    expect(only.other()).toBeNull(); // no "View Consolidated" link

    const both = createStatementBasis(() => bothBases);
    expect(both.basis()).toBe("consolidated");
    expect(switchText(both.other()!)).toBe("View Standalone");
    expect(shown(both.tables()[1], "Sales", "Mar 2018")).toBe("2.00");
    both.toggle();
    expect(both.basis()).toBe("standalone");
    expect(basisText(both.basis())).toBe("Standalone Figures in Rs. Crores");
    expect(switchText(both.other()!)).toBe("View Consolidated");
    // Every table now shows the standalone lines.
    expect(both.tables()).toEqual(statementTables(bothBases, "standalone"));
    expect(shown(both.tables()[1], "Sales", "Mar 2018")).toBe("1.33");
    expect(shown(both.tables()[4], "Debtor Days", "Mar 2018")).toBe("332");
    dispose();
  });
}

function reqFund005A5() {
  const pl = annualRows(saptak, "standalone");
  expect(shown(pl, "Other Income", "Mar 2018")).toBe("0.00");
  const quarters = quarterlyRows(saptak, "standalone");
  expect(quarters.headers.slice(0, 4)).toEqual(["Jun 2024", "Sep 2024", "Dec 2024", "Mar 2025"]);
  for (const q of ["Jun 2024", "Sep 2024", "Dec 2024"]) for (const r of quarters.rows) expect(shown(quarters, r.label, q)).toBe("—");
  expect(shown(quarters, "Sales", "Mar 2025")).toBe("0.00");
  // Saptak's cash flows start in Mar 2018: the shared Mar 2017 column is "—" throughout.
  const cf = statementTables(saptak, "standalone")[3];
  for (const r of cf.rows) expect(shown(cf, r.label, "Mar 2017")).toBe("—");
}

describe("REQ-FUND-005 statement tables", () => {
  it("REQ-FUND-005.A1 Saptak P&L Mar 2018/TTM/Mar 2026 values", reqFund005A1);
  it("REQ-FUND-005.A2 Debtor Days 319 and — for zero Sales", reqFund005A2);
  it("REQ-FUND-005.A3 POLYCAB annual and quarterly Sales", reqFund005A3);
  it("REQ-FUND-005.A4 basis label, link presence, toggle switches all tables", reqFund005A4);
  it("REQ-FUND-005.A5 a period with no values is — throughout, a missing line inside one is 0", reqFund005A5);

  it("shows 0% for a zero numerator and — for a zero or negative Sales", () => {
    expect(cellText(ratio(0, 5), "pct")).toBe("0%");
    expect(ratio(1, 0)).toBeNull();
    expect(ratio(1, -2, true)).toBeNull();
    expect(cellText(ratio(1, -2), "pct")).toBe("-50%");
  });

  it("shows Tax % and Dividend Payout % as 0% when nothing was paid, even with no profit", () => {
    const pl = annualRows(saptak, "standalone");
    for (const y of ["Mar 2017", "Mar 2022"]) {
      expect(shown(pl, "Tax %", y)).toBe("0%");
      expect(shown(pl, "Dividend Payout %", y)).toBe("0%");
    }
  });

  it("shows — for a year with no stored year-end price", () => {
    expect(shown(ratioRows(saptak, "standalone"), "Year-end price (₹)", "Mar 2017")).toBe("—");
    expect(shown(ratioRows(saptak, "standalone"), "Year-end price (₹)", "Mar 2018")).toBe("14.87");
  });

  it("leaves the TTM Dividend Payout as —", () => {
    expect(shown(annualRows(saptak, "standalone"), "Dividend Payout %", "TTM")).toBe("—");
  });
});

describe("REQ-FUND-003 Summary values", () => {
  it("TTM net profit is the Profit & Loss TTM figure", () => {
    const pl = annualRows(saptak, "standalone");
    expect(summaryText(summaryValues(saptak, "standalone").ttmProfit, "crore")).toBe(`₹ ${shown(pl, "Net Profit", "TTM")} Cr`);
  });

  it("missing inputs are —, never 0; P/E is — for a negative or zero TTM", () => {
    const empty: CompanyFundamentals = {
      listing_id: 2,
      as_of: "2026-12-24T00:00:00.000Z",
      companies: [{ company_name: "EMPTY", basis: "standalone", as_of: "2026-12-24T00:00:00.000Z" } as CompanyFundamentals["companies"][0]],
      financials: {},
    };
    const v = summaryValues(empty, "standalone");
    expect(v).toEqual({
      marketCap: null, price: null, faceValue: null, pe: null, ttmProfit: null,
      netWorth: null, borrowings: null, cash: null, periodLabel: null,
    });
    expect(summaryText(v.netWorth, "crore")).toBe("—");
    expect(summaryValues(saptak, "standalone").pe).toBeNull();
    const zero: CompanyFundamentals = {
      ...empty,
      companies: [{ ...saptak.companies[0], market_cap: 100 }],
      financials: {
        standalone: {
          results_quarterly: ["2025-12-31", "2026-03-31", "2026-06-30", "2026-09-30"].map((period_end, i) => ({
            item: "net_profit", period_end, value: [1, -1, 2, -2][i], unit: "inr_crore",
          })),
        },
      },
    };
    expect(summaryValues(zero, "standalone").ttmProfit).toBe(0);
    expect(summaryValues(zero, "standalone").pe).toBeNull();
    // Fewer than four quarters stored: no TTM, rather than a partial sum.
    const three = structuredClone(zero);
    three.financials.standalone!.results_quarterly = three.financials.standalone!.results_quarterly!.slice(1);
    expect(summaryValues(three, "standalone").ttmProfit).toBeNull();
  });
});

describe("REQ-FUND-004 the Price card's basis", () => {
  it("takes the other basis's prices when the opening basis stores none", () => {
    const both: CompanyFundamentals = structuredClone(saptak);
    both.financials.consolidated = { results_annual: structuredClone(saptak.financials.standalone!.results_annual) };
    both.companies = [...both.companies, { ...both.companies[0], basis: "consolidated" }];
    expect(priceBasis(both)).toBe("standalone");
    expect(pricePoints(both, priceBasis(both)).length).toBe(10);
  });
});
