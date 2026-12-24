/*
 * The company's raw fundamentals as the owner's hub returns them (GET /v1/listings/{listing}/fundamentals/company,
 * hub REQ-SCR-009). The Rust side passes this body through unchanged, so the shape here is the hub's, field for field.
 */

export type Basis = "consolidated" | "standalone";

export type Statement = "results_annual" | "results_quarterly" | "balance_sheet" | "cash_flow" | "market";

export type FundamentalsUnit = "inr_crore" | "inr" | "shares";

/** One stored value: a line of a statement at a period end ("2026-03-31"). */
export type LineItem = { item: string; period_end: string; value: number; unit: FundamentalsUnit };

export type CompanyRow = {
  basis: Basis;
  company_name: string;
  face_value: number;
  current_price: number;
  market_cap: number;
  as_of: string;
};

export type CompanyFundamentals = {
  listing_id: number;
  as_of: string;
  companies: CompanyRow[];
  financials: Partial<Record<Basis, Partial<Record<Statement, LineItem[]>>>>;
};

const isObject = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** The hub's answer (fetchCompanyData) as the page reads it, or null when it is not a company: a body without its
 *  company rows or statements. The values themselves are the hub's, passed on as they are. */
export function parseCompany(raw: unknown): CompanyFundamentals | null {
  if (!isObject(raw) || !Array.isArray(raw.companies) || !isObject(raw.financials)) return null;
  if (!raw.companies.every((c) => isObject(c) && typeof c.company_name === "string")) return null;
  return raw as CompanyFundamentals;
}
