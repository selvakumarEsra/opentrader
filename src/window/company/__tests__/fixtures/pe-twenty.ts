/* A made-up company for Stock P/E (REQ-FUND-003.A2): market cap ₹ 1,000 Cr, four quarters of net profit summing to 50. */
import type { CompanyFundamentals } from "../../types";

const quarter = (period_end: string, value: number) => ({ item: "net_profit", period_end, value, unit: "inr_crore" as const });

export const peTwenty: CompanyFundamentals = {
  listing_id: 1,
  as_of: "2026-12-24T15:20:35.000Z",
  companies: [
    { company_name: "PE TWENTY LTD", face_value: 1, current_price: 100, market_cap: 1000, basis: "standalone", as_of: "2026-12-24T15:20:35.000Z" },
  ],
  financials: {
    standalone: {
      results_quarterly: [quarter("2025-12-31", 10), quarter("2026-03-31", 12), quarter("2026-06-30", 13), quarter("2026-09-30", 15)],
    },
  },
};
