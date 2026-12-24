/* Saptak's lines under both bases, the consolidated Mar 2018 Sales changed to 2.00 so a switch of basis is visible. */
import type { CompanyFundamentals } from "../../types";
import { saptak } from "./saptak";

const standalone = saptak.financials.standalone!;

export const bothBases: CompanyFundamentals = {
  ...saptak,
  companies: [...saptak.companies, { ...saptak.companies[0], basis: "consolidated" }],
  financials: {
    standalone,
    consolidated: {
      ...standalone,
      results_annual: standalone.results_annual!.map((r) =>
        r.item === "sales" && r.period_end === "2018-03-31" ? { ...r, value: 2 } : r,
      ),
    },
  },
};
