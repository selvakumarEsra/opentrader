/*
 * The Company page's statement tables, computed from the hub's raw lines (specs/fundamentals-view.md REQ-FUND-005).
 * The hub stores only what the filings give; every derived line (Expenses, Operating Profit, the percentages, TTM,
 * Debtor Days) is computed here, by the spec's formulas.
 *
 * A column whose period has no value for any line of its table shows "—" in every row; inside a period that has
 * values, a missing line counts as 0 (REQ-FUND-005.A5).
 */
import { dateText, numberText } from "../../i18n/format";
import { translateWith } from "../../i18n/translator";
import type { Basis, CompanyFundamentals, CompanyRow, LineItem, Statement } from "./types";

/** A value of a table, or null for "—". */
export type Cell = number | null;

export type RowKind = "money" | "pct" | "days";

export type StatementRow = { label: string; kind: RowKind; total?: boolean; values: Cell[] };

export type StatementTableModel = {
  id: "quarters" | "pl" | "bs" | "cf" | "ratios";
  title: string;
  /** The quarterly table is headed "Figures in ₹ crore"; the others name their basis. */
  namesBasis: boolean;
  headers: string[];
  rows: StatementRow[];
};

/** Months since year 0 of a "YYYY-MM-DD" period end, so periods step by 3 or 12. */
const monthIndex = (periodEnd: string): number => Number(periodEnd.slice(0, 4)) * 12 + Number(periodEnd.slice(5, 7)) - 1;

/** The column header of a period: "Mar 2026" in the interface language. */
export function periodHeader(month: number): string {
  return dateText(Date.UTC(Math.floor(month / 12), month % 12, 1), { month: "short", year: "numeric", timeZone: "UTC" });
}

/** num ÷ den, or null when den is 0 (or negative, for the ratios over Sales) or either side is unknown. */
export function ratio(num: Cell, den: Cell, negativeDenIsDash = false): Cell {
  if (num === null || den === null || den === 0 || (negativeDenIsDash && den < 0)) return null;
  return num / den;
}

/** A share of a total (Tax %, Dividend Payout %): 0 when nothing was paid, whatever the total; else ratio(). */
function share(num: Cell, den: Cell): Cell {
  return num === 0 ? 0 : ratio(num, den);
}

/** The text of a cell: money with 2 decimals, whole percentages and days, "—" for no value. */
export function cellText(cell: Cell, kind: RowKind): string {
  if (cell === null) return "—";
  if (kind === "pct") return numberText((Math.round(cell * 100) || 0) / 100, { style: "percent", maximumFractionDigits: 0 });
  if (kind === "days") return numberText(Math.round(cell) || 0, { maximumFractionDigits: 0 });
  // Rounded first so a sum like -0.0000001 reads 0.00, not -0.00.
  return numberText(Math.round(cell * 100) / 100 || 0, { minimumFractionDigits: 2, maximumFractionDigits: 2 });
}

/** The bases the hub has data for, consolidated first. */
export function availableBases(data: CompanyFundamentals): Basis[] {
  return (["consolidated", "standalone"] as const).filter((b) =>
    Object.values(data.financials[b] ?? {}).some((rows) => (rows?.length ?? 0) > 0),
  );
}

/** The header note for the basis shown. */
export function basisText(basis: Basis): string {
  return basis === "consolidated" ? "Consolidated Figures in Rs. Crores" : "Standalone Figures in Rs. Crores";
}

/** The link switching to the other basis. */
export function switchText(other: Basis): string {
  return other === "consolidated" ? "View Consolidated" : "View Standalone";
}

/** A basis's stored values: statement → item → month index → value. */
type Lines = Map<Statement, Map<string, Map<number, number>>>;

function linesOf(data: CompanyFundamentals, basis: Basis): Lines {
  const lines: Lines = new Map();
  for (const [statement, rows] of Object.entries(data.financials[basis] ?? {}) as [Statement, LineItem[] | undefined][]) {
    const byItem = new Map<string, Map<number, number>>();
    for (const r of rows ?? []) {
      let byMonth = byItem.get(r.item);
      if (!byMonth) byItem.set(r.item, (byMonth = new Map()));
      byMonth.set(monthIndex(r.period_end), r.value);
    }
    lines.set(statement, byItem);
  }
  return lines;
}

/** The items a table reads, by statement: a period has values for the table when any of them is stored there. */
type Sources = [Statement, readonly string[]][];

/** A line's value at one column: the getter gives each raw item, 0 when missing; `has` tells whether it is stored. */
type Get = ((item: string) => number) & { has: (item: string) => boolean };
type Line = { label: string; kind: RowKind; total?: boolean; at: (get: Get) => Cell };

function hasValues(lines: Lines, sources: Sources, month: number): boolean {
  return sources.some(([s, items]) => items.some((i) => lines.get(s)?.get(i)?.has(month)));
}

/** A getter over the table's sources summing the given months (one month for a period, four quarters for TTM). */
function getter(lines: Lines, sources: Sources, months: readonly number[]): Get {
  const get = (item: string): number => {
    for (const [s] of sources) {
      const byMonth = lines.get(s)?.get(item);
      if (byMonth) return months.reduce((sum, m) => sum + (byMonth.get(m) ?? 0), 0);
    }
    return 0;
  };
  const has = (item: string): boolean => sources.some(([s]) => months.some((m) => lines.get(s)?.get(item)?.has(m)));
  return Object.assign(get, { has });
}

/** A column of a table: every line's value, or "—" throughout when none of the months has a value. */
function column(lines: Lines, sources: Sources, table: readonly Line[], months: readonly number[]): Cell[] {
  if (!months.some((m) => hasValues(lines, sources, m))) return table.map(() => null);
  const get = getter(lines, sources, months);
  return table.map((l) => l.at(get));
}

function rowsOf(table: readonly Line[], columns: Cell[][]): StatementRow[] {
  return table.map((l, i) => ({ label: l.label, kind: l.kind, total: l.total, values: columns.map((c) => c[i]) }));
}

/** The results rows shared by the quarterly table and Profit & Loss; only Expenses is read differently. */
function resultLines(expenses: (get: Get) => number): Line[] {
  const operating = (get: Get) => get("sales") - expenses(get);
  return [
    { label: "Sales", kind: "money", at: (g) => g("sales") },
    { label: "Expenses", kind: "money", at: expenses },
    { label: "Operating Profit", kind: "money", total: true, at: operating },
    { label: "OPM %", kind: "pct", at: (g) => ratio(operating(g), g("sales"), true) },
    { label: "Other Income", kind: "money", at: (g) => g("other_income") },
    { label: "Interest", kind: "money", at: (g) => g("interest") },
    { label: "Depreciation", kind: "money", at: (g) => g("depreciation") },
    { label: "Profit before tax", kind: "money", at: (g) => g("profit_before_tax") },
    { label: "Tax %", kind: "pct", at: (g) => share(g("tax"), g("profit_before_tax")) },
    { label: "Net Profit", kind: "money", total: true, at: (g) => g("net_profit") },
  ];
}

const QUARTER_LINES = resultLines((g) => g("expenses"));
const QUARTER_SOURCES: Sources = [
  ["results_quarterly", ["sales", "expenses", "other_income", "interest", "depreciation", "profit_before_tax", "tax", "net_profit"]],
];

const ANNUAL_EXPENSES = (g: Get) =>
  g("raw_material_cost") - g("change_in_inventory") + g("power_and_fuel") + g("other_mfr_exp") + g("employee_cost") +
  g("selling_and_admin") + g("other_expenses");
const ANNUAL_LINES: Line[] = [
  ...resultLines(ANNUAL_EXPENSES),
  { label: "Dividend Payout %", kind: "pct", at: (g) => share(g("dividend_amount"), g("net_profit")) },
];
const ANNUAL_SOURCES: Sources = [
  ["results_annual", [
    "sales", "raw_material_cost", "change_in_inventory", "power_and_fuel", "other_mfr_exp", "employee_cost",
    "selling_and_admin", "other_expenses", "other_income", "interest", "depreciation", "profit_before_tax", "tax",
    "net_profit", "dividend_amount",
  ]],
];

const stored = (label: string, item: string, total = false): Line => ({ label, kind: "money", total, at: (g) => g(item) });

const BALANCE_LINES: Line[] = [
  stored("Equity Capital", "equity_share_capital"),
  stored("Reserves", "reserves"),
  stored("Borrowings", "borrowings"),
  stored("Other Liabilities", "other_liabilities"),
  stored("Total Liabilities", "total_liabilities", true),
  stored("Fixed Assets", "net_block"),
  stored("CWIP", "capital_work_in_progress"),
  stored("Investments", "investments"),
  stored("Other Assets", "other_assets"),
  stored("Total Assets", "total_assets", true),
];
const BALANCE_SOURCES: Sources = [
  ["balance_sheet", [
    "equity_share_capital", "reserves", "borrowings", "other_liabilities", "total_liabilities", "net_block",
    "capital_work_in_progress", "investments", "other_assets", "total_assets",
  ]],
];

const CASH_LINES: Line[] = [
  stored("Cash from Operating Activity", "cash_from_operating"),
  stored("Cash from Investing Activity", "cash_from_investing"),
  stored("Cash from Financing Activity", "cash_from_financing"),
  stored("Net Cash Flow", "net_cash_flow", true),
];
const CASH_SOURCES: Sources = [["cash_flow", ["cash_from_operating", "cash_from_investing", "cash_from_financing", "net_cash_flow"]]];

const RATIO_LINES: Line[] = [
  {
    label: "Debtor Days",
    kind: "days",
    at: (g) => {
      const r = ratio(g("receivables"), g("sales"), true);
      return r === null ? null : r * 365;
    },
  },
  stored("Receivables", "receivables"),
  stored("Inventory", "inventory"),
  stored("Cash & Bank", "cash_and_bank"),
  // A price is not a line that adds up: a year with no stored price is "—", not 0.00 (REQ-FUND-004.A2).
  { label: "Year-end price (₹)", kind: "money", at: (g) => (g.has("year_end_price") ? g("year_end_price") : null) },
];
const RATIO_SOURCES: Sources = [
  ["balance_sheet", ["receivables", "inventory", "cash_and_bank"]],
  ["results_annual", ["sales"]],
  ["market", ["year_end_price"]],
];

const ANNUAL_STATEMENTS: Statement[] = ["results_annual", "balance_sheet", "cash_flow", "market"];

/**
 * The years shown by the annual tables, oldest first: every year end from the first stored to the last, so a year
 * missing from one statement still has its column ("—") and the tables line up.
 */
function annualMonths(lines: Lines): number[] {
  const months = ANNUAL_STATEMENTS.flatMap((s) => [...(lines.get(s)?.values() ?? [])].flatMap((m) => [...m.keys()]));
  if (months.length === 0) return [];
  const first = Math.min(...months);
  const out: number[] = [];
  for (let m = Math.max(...months); m >= first; m -= 12) out.unshift(m);
  return out;
}

/** The latest 10 quarter ends, oldest first, ending at the latest stored quarter. */
function quarterMonths(lines: Lines): number[] {
  const months = [...(lines.get("results_quarterly")?.values() ?? [])].flatMap((m) => [...m.keys()]);
  if (months.length === 0) return [];
  const last = Math.max(...months);
  return Array.from({ length: 10 }, (_, i) => last - 3 * (9 - i));
}

function table(
  lines: Lines,
  id: StatementTableModel["id"],
  title: string,
  defs: readonly Line[],
  sources: Sources,
  months: readonly number[],
): StatementTableModel {
  const columns = months.map((m) => column(lines, sources, defs, [m]));
  return { id, title, namesBasis: id !== "quarters", headers: months.map(periodHeader), rows: rowsOf(defs, columns) };
}

export function quarterlyRows(data: CompanyFundamentals, basis: Basis): StatementTableModel {
  const lines = linesOf(data, basis);
  return table(lines, "quarters", "Quarterly Results", QUARTER_LINES, QUARTER_SOURCES, quarterMonths(lines));
}

/** The TTM column: the latest four quarters summed, per quarterly line (Profit & Loss and the Summary share it). */
function ttmColumn(lines: Lines): Cell[] {
  return column(lines, QUARTER_SOURCES, QUARTER_LINES, quarterMonths(lines).slice(-4));
}

/** Profit & Loss: one column per year, then TTM, the latest four quarters summed (its Dividend Payout is "—"). */
export function annualRows(data: CompanyFundamentals, basis: Basis): StatementTableModel {
  const lines = linesOf(data, basis);
  const years = table(lines, "pl", "Profit & Loss", ANNUAL_LINES, ANNUAL_SOURCES, annualMonths(lines));
  const ttm = [...ttmColumn(lines), null];
  return {
    ...years,
    headers: [...years.headers, "TTM"],
    rows: years.rows.map((r, i) => ({ ...r, values: [...r.values, ttm[i]] })),
  };
}

export function balanceRows(data: CompanyFundamentals, basis: Basis): StatementTableModel {
  const lines = linesOf(data, basis);
  return table(lines, "bs", "Balance Sheet", BALANCE_LINES, BALANCE_SOURCES, annualMonths(lines));
}

export function cashFlowRows(data: CompanyFundamentals, basis: Basis): StatementTableModel {
  const lines = linesOf(data, basis);
  return table(lines, "cf", "Cash Flows", CASH_LINES, CASH_SOURCES, annualMonths(lines));
}

export function ratioRows(data: CompanyFundamentals, basis: Basis): StatementTableModel {
  const lines = linesOf(data, basis);
  return table(lines, "ratios", "Ratios", RATIO_LINES, RATIO_SOURCES, annualMonths(lines));
}

/** A point of the Price chart (REQ-FUND-004): a stored year-end price, or the current price ("Now"). */
export type PricePoint = { month: number | null; value: number };

/**
 * The Price chart's points, oldest first: one per stored year-end price of the basis, then the current price. A year
 * with no stored price has no point (REQ-FUND-004.A2); it is not drawn at 0.
 */
/** The basis whose year-end prices the Price card draws: the page's opening basis, or the other one when it has none. */
export function priceBasis(data: CompanyFundamentals): Basis {
  const hasPrices = (b: Basis) => (data.financials[b]?.market ?? []).some((r) => r.item === "year_end_price");
  const bases = availableBases(data);
  return bases.find(hasPrices) ?? (["consolidated", "standalone"] as Basis[]).find(hasPrices) ?? bases[0] ?? "consolidated";
}

export function pricePoints(data: CompanyFundamentals, basis: Basis): PricePoint[] {
  const years = (data.financials[basis]?.market ?? [])
    .filter((r) => r.item === "year_end_price")
    .map((r) => ({ month: monthIndex(r.period_end), value: r.value }))
    .sort((a, b) => a.month - b.month);
  const company = data.companies.find((c) => c.basis === basis) ?? data.companies[0];
  return company ? [...years, { month: null, value: company.current_price }] : years;
}

/** The Price chart's value axis: from 0 to a round top, with gridlines at a round step (1, 2 or 5 × 10ⁿ), about 5. */
export function priceAxis(max: number): { top: number; ticks: number[] } {
  if (!(max > 0)) return { top: 1, ticks: [0, 1] };
  const raw = max / 5;
  const pow = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 5, 10].map((k) => k * pow).find((s) => s >= raw) ?? 10 * pow;
  const count = Math.ceil(max / step - 1e-9);
  // Multiplied, not added up, so 0.1 steps don't drift into 0.30000000000000004.
  const ticks = Array.from({ length: count + 1 }, (_, i) => Number((i * step).toPrecision(12)));
  return { top: ticks[ticks.length - 1], ticks };
}

/** The five statement tables of the page, in page order, for one basis. */
export function statementTables(data: CompanyFundamentals, basis: Basis): StatementTableModel[] {
  return [quarterlyRows, annualRows, balanceRows, cashFlowRows, ratioRows].map((f) => f(data, basis));
}

/** The Summary's values (REQ-FUND-003): the company row's figures, TTM net profit, and the latest year's balance sheet. */
export type SummaryValues = {
  marketCap: Cell;
  price: Cell;
  faceValue: Cell;
  pe: Cell;
  ttmProfit: Cell;
  netWorth: Cell;
  borrowings: Cell;
  cash: Cell;
  /** The latest annual period, "Mar 2026", or null when the company has no annual data. */
  periodLabel: string | null;
};

/** The basis the page opens on: consolidated when the hub has it, as the statement tables do. */
export function openingBasis(data: CompanyFundamentals): Basis {
  return availableBases(data)[0] ?? data.companies[0]?.basis ?? "consolidated";
}

/** The company row of a basis (the first row when that basis has none of its own). */
export function companyRow(data: CompanyFundamentals, basis: Basis): CompanyRow | undefined {
  return data.companies.find((c) => c.basis === basis) ?? data.companies[0];
}

const known = (v: unknown): Cell => (typeof v === "number" && Number.isFinite(v) ? v : null);

/** A stored value of one item at one month, or null: the Summary shows "—" for a missing input, never 0. */
function storedAt(lines: Lines, statement: Statement, item: string, month: number | undefined): Cell {
  if (month === undefined) return null;
  return lines.get(statement)?.get(item)?.get(month) ?? null;
}

/**
 * The Summary's figures for one basis. Unlike the tables (where a line missing inside a period with data counts as 0),
 * a Summary value whose inputs are not all stored is "—", never 0 or a partial sum:
 * - Net Profit (TTM): net profit of the latest four quarters, each of the four stored;
 * - Net Worth: equity capital + reserves, Borrowings, Cash & Bank: the latest year's stored values.
 */
export function summaryValues(data: CompanyFundamentals, basis: Basis): SummaryValues {
  const lines = linesOf(data, basis);
  const row = companyRow(data, basis);
  const marketCap = known(row?.market_cap);
  const quarters = quarterMonths(lines).slice(-4);
  const profits = quarters.map((m) => storedAt(lines, "results_quarterly", "net_profit", m));
  const ttmProfit = quarters.length === 4 && profits.every((p) => p !== null) ? profits.reduce<number>((a, p) => a + (p ?? 0), 0) : null;
  const years = annualMonths(lines);
  const last = years.length > 0 ? years[years.length - 1] : undefined;
  const equity = storedAt(lines, "balance_sheet", "equity_share_capital", last);
  const reserves = storedAt(lines, "balance_sheet", "reserves", last);
  return {
    marketCap,
    price: known(row?.current_price),
    faceValue: known(row?.face_value),
    pe: ttmProfit !== null && ttmProfit > 0 ? ratio(marketCap, ttmProfit) : null,
    ttmProfit,
    netWorth: equity === null || reserves === null ? null : equity + reserves,
    borrowings: storedAt(lines, "balance_sheet", "borrowings", last),
    cash: storedAt(lines, "balance_sheet", "cash_and_bank", last),
    periodLabel: last === undefined ? null : periodHeader(last),
  };
}

/** A Summary value as shown: "₹ 10.02 Cr" (crore), "₹ 32.62" (rupees), "20.00" (a ratio), "—" for no value. */
export function summaryText(cell: Cell, unit: "crore" | "rupees" | "ratio"): string {
  if (cell === null) return "—";
  const n = cellText(cell, "money");
  return unit === "crore" ? translateWith("₹ {0} Cr", n) : unit === "rupees" ? `₹ ${n}` : n;
}
