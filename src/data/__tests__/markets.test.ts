import { describe, expect, it } from "vitest";
import type { HubListedCompany } from "../../bindings";
import { filterCompanies } from "../markets";

const c = (listing: string, company_name: string): HubListedCompany => ({ listing, company_name, bases: ["consolidated"], market_cap: null, as_of: "" });
const LIST = [c("NSE:20MICRONS", "20 MICRONS LTD"), c("BSE:ADVPETR-B", "ADVANCE PETROCHEMICALS LTD"), c("NSE:POLYCAB", "POLYCAB INDIA LTD")];

// specs/fundamentals-view.md REQ-FUND-VIEW-011.A2
describe("Markets filter", () => {
  it("matches the name or the symbol, every word, any case", () => {
    expect(filterCompanies(LIST, "").length).toBe(3);
    expect(filterCompanies(LIST, "poly").map((x) => x.listing)).toEqual(["NSE:POLYCAB"]);
    expect(filterCompanies(LIST, "advpetr").map((x) => x.listing)).toEqual(["BSE:ADVPETR-B"]);
    expect(filterCompanies(LIST, "india ltd").map((x) => x.listing)).toEqual(["NSE:POLYCAB"]);
    expect(filterCompanies(LIST, "zzz")).toEqual([]);
  });
});
