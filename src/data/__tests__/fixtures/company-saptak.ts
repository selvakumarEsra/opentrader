/*
 * The design's sample company (Claude Design artboard "Company fundamentals", BSE:506906) as the hub would serve it
 * (market-data-hub REQ-SCR-009): raw values only. The annual costs are all in `other_expenses`, so the design's
 * Expenses line is their sum.
 */
import type { HubFundamentals, HubValue } from "../../../bindings";

const YEARS = ["2017", "2018", "2019", "2020", "2021", "2022", "2023", "2024", "2025", "2026"].map((y) => `${y}-03-31`);
const QUARTERS = ["2025-03-31", "2025-06-30", "2025-09-30", "2025-12-31", "2026-03-31", "2026-06-30", "2026-09-30"];

function series(item: string, periods: string[], values: (number | null)[], unit = "inr_crore"): HubValue[] {
  return values.flatMap((v, i) => (v === null ? [] : [{ item, period_end: periods[i], value: v, unit }]));
}

const annual = [
  ...series("sales", YEARS, [0.08, 1.33, 0.28, 0.0, 0.07, 0.04, 0.08, 0.0, 0.0, -0.06]),
  ...series("other_expenses", YEARS, [0.08, 1.22, 0.27, 0.01, 0.08, 0.04, 0.07, 0.03, 0.09, 0.24]),
  ...series("other_income", YEARS, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
  ...series("interest", YEARS, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
  ...series("depreciation", YEARS, [0, 0, 0, 0, 0.01, 0, 0, 0, 0, 0]),
  ...series("profit_before_tax", YEARS, [0.0, 0.11, 0.01, -0.01, -0.02, 0.0, 0.01, -0.03, -0.09, -0.3]),
  ...series("tax", YEARS, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
  ...series("net_profit", YEARS, [0.0, 0.11, 0.01, -0.01, -0.02, 0.0, 0.01, -0.03, -0.09, -0.3]),
  ...series("dividend_amount", YEARS, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
];

const quarterly = [
  ...series("sales", QUARTERS, [0, 0, 0, 0, 0, 0, 0]),
  ...series("expenses", QUARTERS, [0.08, 0.06, 0.02, 0.11, 0.12, 0.05, 0.01]),
  ...series("operating_profit", QUARTERS, [-0.08, -0.06, -0.02, -0.11, -0.12, -0.05, -0.01]),
  ...series("other_income", QUARTERS, [0, 0, 0, 0, 0, 0, 0]),
  ...series("interest", QUARTERS, [0, 0, 0, 0, 0, 0, 0]),
  ...series("depreciation", QUARTERS, [0, 0, 0, 0, 0, 0, 0]),
  ...series("profit_before_tax", QUARTERS, [-0.08, -0.06, -0.02, -0.11, -0.12, -0.05, -0.01]),
  ...series("tax", QUARTERS, [0, 0, 0, 0, 0, 0, 0]),
  ...series("net_profit", QUARTERS, [-0.08, -0.06, -0.02, -0.11, -0.12, -0.05, -0.01]),
];

const balance = [
  ...series("equity_share_capital", YEARS, [10.72, 10.72, 10.72, 10.73, 10.73, 10.73, 10.73, 10.73, 10.73, 1.07]),
  ...series("reserves", YEARS, [-12.97, -12.86, -12.85, -12.86, -12.88, -12.87, -12.87, -12.9, -12.99, -2.58]),
  ...series("borrowings", YEARS, [2.42, 2.76, 2.78, 2.78, 2.78, 2.89, 2.89, 2.33, 2.37, 2.65]),
  ...series("other_liabilities", YEARS, [0.01, 1.25, 0.94, 0.95, 0.86, 0.85, 0.82, 0.0, 0.02, 0.01]),
  ...series("total_liabilities", YEARS, [0.18, 1.87, 1.59, 1.6, 1.49, 1.6, 1.57, 0.16, 0.13, 1.15]),
  ...series("net_block", YEARS, [0.01, 0.01, 0.01, 0.01, 0, 0, 0, 0, 0, 0]),
  ...series("capital_work_in_progress", YEARS, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
  ...series("investments", YEARS, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
  ...series("other_assets", YEARS, [0.17, 1.86, 1.58, 1.59, 1.49, 1.6, 1.57, 0.16, 0.13, 1.15]),
  ...series("total_assets", YEARS, [0.18, 1.87, 1.59, 1.6, 1.49, 1.6, 1.57, 0.16, 0.13, 1.15]),
  ...series("receivables", YEARS, [0.07, 1.21, 0.08, 0.08, 0.07, 0.07, 0.07, 0, 0, 0]),
  ...series("inventory", YEARS, [0, 0.07, 0.07, 0.07, 0, 0, 0, 0, 0, 0]),
  ...series("cash_and_bank", YEARS, [0.05, 0.05, 0.01, 0.01, 0.02, 0.01, 0.14, 0.03, 0.01, 0.25]),
];

const cash = [
  ...series("cash_from_operating", YEARS, [0, 0.01, -0.06, -0.01, 0.01, -0.12, 0.13, -0.65, -0.06, -1.09]),
  ...series("cash_from_investing", YEARS, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
  ...series("cash_from_financing", YEARS, [0, 0, 0.02, 0.01, 0, 0.11, 0, 0.54, 0.04, 1.34]),
  ...series("net_cash_flow", YEARS, [0, 0.01, -0.04, 0, 0.01, -0.01, 0.13, -0.12, -0.02, 0.24]),
];

const market = series("year_end_price", YEARS, [null, 14.87, 6.12, 2.95, 2.87, 2.87, 2.82, 3.75, 3.2, 44.03], "inr");

export const SAPTAK: HubFundamentals = {
  listing_id: "506906",
  as_of: "2026-12-19T03:10:00Z",
  companies: [
    { basis: "consolidated", company_name: "Saptak Chem & Business Ltd", face_value: 10, current_price: 32.62, market_cap: 10.02, as_of: "2026-12-19T03:10:00Z" },
  ],
  financials: {
    consolidated: { results_annual: annual, results_quarterly: quarterly, balance_sheet: balance, cash_flow: cash, market },
  },
};
