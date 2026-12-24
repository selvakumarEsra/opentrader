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
