/* NSE:POLYCAB (consolidated) from the owner's hub, trimmed to the Sales lines the statement-table tests read. */
import type { CompanyFundamentals } from "../../types";

export const polycab: CompanyFundamentals = {
  listing_id: 1001,
  as_of: "2026-12-24T10:00:00Z",
  companies: [
    {company_name: "POLYCAB INDIA LTD", face_value: 10.0, current_price: 7145.0, market_cap: 107682.31, basis: "consolidated", as_of: "2026-12-24T10:00:00Z"},
  ],
  financials: {
    consolidated: {
      results_annual: [
        { item: "sales", period_end: "2017-03-31", value: 5500.12, unit: "inr_crore" },
        { item: "sales", period_end: "2018-03-31", value: 6770.3, unit: "inr_crore" },
        { item: "sales", period_end: "2019-03-31", value: 7985.55, unit: "inr_crore" },
        { item: "sales", period_end: "2020-03-31", value: 8829.96, unit: "inr_crore" },
        { item: "sales", period_end: "2021-03-31", value: 8792.23, unit: "inr_crore" },
        { item: "sales", period_end: "2022-03-31", value: 12203.76, unit: "inr_crore" },
        { item: "sales", period_end: "2023-03-31", value: 14107.78, unit: "inr_crore" },
        { item: "sales", period_end: "2024-03-31", value: 18039.44, unit: "inr_crore" },
        { item: "sales", period_end: "2025-03-31", value: 22408.31, unit: "inr_crore" },
        { item: "sales", period_end: "2026-03-31", value: 28883.79, unit: "inr_crore" },
      ],
      results_quarterly: [
        { item: "sales", period_end: "2024-06-30", value: 4698.03, unit: "inr_crore" },
        { item: "sales", period_end: "2024-09-30", value: 5498.42, unit: "inr_crore" },
        { item: "sales", period_end: "2024-12-31", value: 5226.06, unit: "inr_crore" },
        { item: "sales", period_end: "2025-03-31", value: 6985.8, unit: "inr_crore" },
        { item: "sales", period_end: "2025-06-30", value: 5905.98, unit: "inr_crore" },
        { item: "sales", period_end: "2025-09-30", value: 6477.21, unit: "inr_crore" },
        { item: "sales", period_end: "2025-12-31", value: 7636.13, unit: "inr_crore" },
        { item: "sales", period_end: "2026-03-31", value: 8864.48, unit: "inr_crore" },
        { item: "sales", period_end: "2026-06-30", value: 8209.73, unit: "inr_crore" },
        { item: "sales", period_end: "2026-09-30", value: 9898.9, unit: "inr_crore" },
      ],
    },
  },
};
