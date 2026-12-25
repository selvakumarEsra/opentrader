/*
 * The company page's figures (specs/fundamentals-view.md REQ-FUND-VIEW-004 … 007, 009), computed from the hub's raw
 * values. The hub stores only what the company reported (sales, the cost lines, tax, …); every derived line here
 * (Expenses, Operating Profit, OPM %, Tax %, TTM, Net Worth, P/E, the ratios) follows the fixed rules of
 * REQ-FUND-VIEW-005. A value whose inputs are missing is missing (null), never 0.
 */
import type { HubCompany, HubFundamentals, HubValue } from "../bindings";

export type Basis = "consolidated" | "standalone";

/** How a row's values are written: ₹ crore, a whole percent, days, or a price in ₹. */
export type RowKind = "money" | "percent" | "days" | "price";

export type Row = { label: string; kind: RowKind; values: (number | null)[]; strong?: boolean };

/** A statement table: its period ends (YYYY-MM-DD, oldest first; "TTM" for the trailing column) and rows. */
export type Table = { periods: string[]; rows: Row[] };

/** item → period end → value, for one statement. */
type Pivot = Map<string, Map<string, number>>;

export function pivot(values: readonly HubValue[] | undefined): Pivot {
  const out: Pivot = new Map();
  for (const v of values ?? []) {
    if (v.value === null || !Number.isFinite(v.value)) continue;
    let m = out.get(v.item);
    if (!m) out.set(v.item, (m = new Map()));
    m.set(v.period_end, v.value);
  }
  return out;
}

/** The latest period end of a statement, or null when it has none. */
function latest(p: Pivot): string | null {
  let best: string | null = null;
  for (const m of p.values()) for (const d of m.keys()) if (!best || d > best) best = d;
  return best;
}

/** The last day of the month `months` after the month of `date` (YYYY-MM-DD). */
export function monthEndFrom(date: string, months: number): string {
  const [y, m] = date.split("-").map(Number);
  const total = y * 12 + (m - 1) + months;
  const yy = Math.floor(total / 12);
  const mm = total % 12; // 0-based
  const last = new Date(Date.UTC(yy, mm + 1, 0)).getUTCDate();
  return `${yy}-${String(mm + 1).padStart(2, "0")}-${String(last).padStart(2, "0")}`;
}

/** The fixed window of REQ-FUND-VIEW-006: `count` period ends `step` months apart, ending with `end`, oldest first. */
export function periodWindow(end: string | null, count: number, step: number): string[] {
  if (!end) return [];
  return Array.from({ length: count }, (_, i) => monthEndFrom(end, -step * (count - 1 - i)));
}

const at = (p: Pivot, item: string, period: string): number | null => p.get(item)?.get(period) ?? null;

const add = (...xs: (number | null)[]): number | null => (xs.some((x) => x === null) ? null : xs.reduce<number>((a, b) => a + (b as number), 0));
const sub = (a: number | null, b: number | null): number | null => (a === null || b === null ? null : a - b);
const ratio = (a: number | null, b: number | null): number | null => (a === null || b === null || b === 0 ? null : a / b);

/** The annual cost lines whose sum, less the change in inventory, is Expenses (REQ-FUND-VIEW-005). */
const COST_LINES = ["raw_material_cost", "power_and_fuel", "other_mfr_exp", "employee_cost", "selling_and_admin", "other_expenses"];

/** Annual Expenses: a missing cost line counts as none, but a year with no cost line at all has no Expenses. */
export function annualExpenses(p: Pivot, period: string): number | null {
  const lines = COST_LINES.map((i) => at(p, i, period));
  if (lines.every((x) => x === null)) return null;
  return lines.reduce<number>((a, b) => a + (b ?? 0), 0) - (at(p, "change_in_inventory", period) ?? 0);
}

/** One result line set (annual year, a quarter, or TTM). */
type Results = {
  sales: number | null;
  expenses: number | null;
  operatingProfit: number | null;
  otherIncome: number | null;
  interest: number | null;
  depreciation: number | null;
  profitBeforeTax: number | null;
  tax: number | null;
  netProfit: number | null;
  dividend?: number | null;
};

function annualAt(p: Pivot, d: string): Results {
  const sales = at(p, "sales", d);
  const expenses = annualExpenses(p, d);
  return {
    sales,
    expenses,
    operatingProfit: sub(sales, expenses),
    otherIncome: at(p, "other_income", d),
    interest: at(p, "interest", d),
    depreciation: at(p, "depreciation", d),
    profitBeforeTax: at(p, "profit_before_tax", d),
    tax: at(p, "tax", d),
    netProfit: at(p, "net_profit", d),
    dividend: at(p, "dividend_amount", d),
  };
}

function quarterAt(p: Pivot, d: string): Results {
  return {
    sales: at(p, "sales", d),
    expenses: at(p, "expenses", d),
    operatingProfit: at(p, "operating_profit", d),
    otherIncome: at(p, "other_income", d),
    interest: at(p, "interest", d),
    depreciation: at(p, "depreciation", d),
    profitBeforeTax: at(p, "profit_before_tax", d),
    tax: at(p, "tax", d),
    netProfit: at(p, "net_profit", d),
  };
}

/** Trailing twelve months: the sum of the last 4 consecutive quarters, or null when fewer are stored. */
export function ttm(quarterly: Pivot): Results | null {
  const end = latest(quarterly);
  if (!end) return null;
  const quarters = periodWindow(end, 4, 3);
  const qs = quarters.map((d) => quarterAt(quarterly, d));
  // Consecutive: each of the 4 quarters has stored something.
  if (qs.some((q) => Object.values(q).every((v) => v === null))) return null;
  const sum = (k: keyof Results) => add(...qs.map((q) => q[k] ?? null));
  return {
    sales: sum("sales"),
    expenses: sum("expenses"),
    operatingProfit: sum("operatingProfit"),
    otherIncome: sum("otherIncome"),
    interest: sum("interest"),
    depreciation: sum("depreciation"),
    profitBeforeTax: sum("profitBeforeTax"),
    tax: sum("tax"),
    netProfit: sum("netProfit"),
  };
}

function resultRows(cols: (Results | null)[], annual: boolean): Row[] {
  const col = (f: (r: Results) => number | null) => cols.map((r) => (r ? f(r) : null));
  const rows: Row[] = [
    { label: "Sales", kind: "money", values: col((r) => r.sales) },
    { label: "Expenses", kind: "money", values: col((r) => r.expenses) },
    { label: "Operating Profit", kind: "money", values: col((r) => r.operatingProfit), strong: true },
    // A margin of no sales means nothing: missing when Sales is 0 or below.
    { label: "OPM %", kind: "percent", values: col((r) => (r.sales !== null && r.sales > 0 ? ratio(r.operatingProfit, r.sales) : null)) },
    { label: "Other Income", kind: "money", values: col((r) => r.otherIncome) },
    { label: "Interest", kind: "money", values: col((r) => r.interest) },
    { label: "Depreciation", kind: "money", values: col((r) => r.depreciation) },
    { label: "Profit before tax", kind: "money", values: col((r) => r.profitBeforeTax) },
    { label: "Tax %", kind: "percent", values: col((r) => ratio(r.tax, r.profitBeforeTax)) },
    { label: "Net Profit", kind: "money", values: col((r) => r.netProfit), strong: true },
  ];
  if (annual) rows.push({ label: "Dividend Payout %", kind: "percent", values: col((r) => (r.dividend === undefined ? null : ratio(r.dividend, r.netProfit))) });
  return rows;
}

/** The statements of one basis. */
export type Statements = {
  annual: Pivot;
  quarterly: Pivot;
  balance: Pivot;
  cash: Pivot;
  market: Pivot;
};

export function statementsOf(data: HubFundamentals, basis: Basis): Statements {
  const f = data.financials[basis] ?? {};
  return {
    annual: pivot(f.results_annual),
    quarterly: pivot(f.results_quarterly),
    balance: pivot(f.balance_sheet),
    cash: pivot(f.cash_flow),
    market: pivot(f.market),
  };
}

/** Profit & Loss: 10 years, then TTM. */
export function annualResults(s: Statements): Table {
  const years = periodWindow(latest(s.annual), 10, 12);
  const t = ttm(s.quarterly);
  const cols: (Results | null)[] = [...years.map((d) => annualAt(s.annual, d)), t ? { ...t, dividend: null } : null];
  return { periods: [...years, "TTM"], rows: resultRows(cols, true) };
}

/** Quarterly Results: 10 quarters. */
export function quarterlyResults(s: Statements): Table {
  const qs = periodWindow(latest(s.quarterly), 10, 3);
  return { periods: qs, rows: resultRows(qs.map((d) => quarterAt(s.quarterly, d)), false) };
}

function itemTable(p: Pivot, lines: [string, string, boolean?][], end: string | null = latest(p)): Table {
  const periods = periodWindow(end, 10, 12);
  return {
    periods,
    rows: lines.map(([label, item, strong]) => ({ label, kind: "money", strong, values: periods.map((d) => at(p, item, d)) })),
  };
}

export function balanceSheet(s: Statements): Table {
  return itemTable(s.balance, [
    ["Equity Capital", "equity_share_capital"],
    ["Reserves", "reserves"],
    ["Borrowings", "borrowings"],
    ["Other Liabilities", "other_liabilities"],
    ["Total Liabilities", "total_liabilities", true],
    ["Fixed Assets", "net_block"],
    ["CWIP", "capital_work_in_progress"],
    ["Investments", "investments"],
    ["Other Assets", "other_assets"],
    ["Total Assets", "total_assets", true],
  ]);
}

export function cashFlow(s: Statements): Table {
  return itemTable(s.cash, [
    ["Cash from Operating Activity", "cash_from_operating"],
    ["Cash from Investing Activity", "cash_from_investing"],
    ["Cash from Financing Activity", "cash_from_financing"],
    ["Net Cash Flow", "net_cash_flow", true],
  ]);
}

/** Ratios, on the balance sheet's years. */
export function ratios(s: Statements): Table {
  const periods = periodWindow(latest(s.balance) ?? latest(s.annual), 10, 12);
  const days = (item: string) => periods.map((d) => {
    // Days of sales mean nothing without sales: missing when Sales is 0 or below.
    const sales = at(s.annual, "sales", d);
    const r = sales !== null && sales > 0 ? ratio(at(s.balance, item, d), sales) : null;
    return r === null ? null : r * 365;
  });
  return {
    periods,
    rows: [
      { label: "Debtor Days", kind: "days", values: days("receivables") },
      { label: "Inventory Days", kind: "days", values: days("inventory") },
      { label: "Receivables", kind: "money", values: periods.map((d) => at(s.balance, "receivables", d)) },
      { label: "Inventory", kind: "money", values: periods.map((d) => at(s.balance, "inventory", d)) },
      { label: "Cash & Bank", kind: "money", values: periods.map((d) => at(s.balance, "cash_and_bank", d)) },
      { label: "Year-end price (₹)", kind: "price", values: periods.map((d) => at(s.market, "year_end_price", d)) },
    ],
  };
}

export type Summary = {
  marketCap: number | null;
  currentPrice: number | null;
  faceValue: number | null;
  pe: number | null;
  ttmNetProfit: number | null;
  /** The latest balance sheet year (YYYY-MM-DD) the three figures below are of. */
  balanceYear: string | null;
  netWorth: number | null;
  borrowings: number | null;
  cashAndBank: number | null;
};

/** The Summary tiles (REQ-FUND-VIEW-004). */
export function summaryFigures(company: HubCompany | undefined, s: Statements): Summary {
  const t = ttm(s.quarterly);
  const year = latest(s.balance);
  const ttmNetProfit = t?.netProfit ?? null;
  const marketCap = company?.market_cap ?? null;
  return {
    marketCap,
    currentPrice: company?.current_price ?? null,
    faceValue: company?.face_value ?? null,
    pe: ttmNetProfit !== null && ttmNetProfit > 0 && marketCap !== null ? marketCap / ttmNetProfit : null,
    ttmNetProfit,
    balanceYear: year,
    netWorth: year ? add(at(s.balance, "equity_share_capital", year), at(s.balance, "reserves", year)) : null,
    borrowings: year ? at(s.balance, "borrowings", year) : null,
    cashAndBank: year ? at(s.balance, "cash_and_bank", year) : null,
  };
}

/** The year-end prices, oldest first (REQ-FUND-VIEW-007). */
export function priceHistory(s: Statements): { period: string; price: number }[] {
  const m = s.market.get("year_end_price");
  return m ? [...m.entries()].sort(([a], [b]) => (a < b ? -1 : 1)).map(([period, price]) => ({ period, price })) : [];
}

/** The bases the hub stored, and the one the page opens on: consolidated when stored (REQ-FUND-VIEW-009). */
export function storedBases(data: HubFundamentals): Basis[] {
  const has = (b: Basis) => data.companies.some((c) => c.basis === b) || Object.keys(data.financials[b] ?? {}).length > 0;
  return (["consolidated", "standalone"] as Basis[]).filter(has);
}

export function defaultBasis(data: HubFundamentals): Basis {
  return storedBases(data)[0] ?? "consolidated";
}

export function companyOf(data: HubFundamentals, basis: Basis): HubCompany | undefined {
  return data.companies.find((c) => c.basis === basis) ?? data.companies[0];
}
