import { describe, expect, it } from "vitest";
import { exchangeBadges } from "../company-page";

// specs/fundamentals-view.md REQ-FUND-VIEW-012.A1, A3, A4
function showsNseThenBseEachOnce() {
  expect(exchangeBadges(["NSE", "BSE"])).toEqual(["NSE", "BSE"]);
  expect(exchangeBadges(["BSE", "NSE"])).toEqual(["NSE", "BSE"]);
  expect(exchangeBadges(["BSE"])).toEqual(["BSE"]);
  expect(exchangeBadges(["BSE", "BSE", "XNYS"])).toEqual(["BSE"]);
  expect(exchangeBadges([])).toEqual([]);
  expect(exchangeBadges(undefined)).toEqual([]);
}

describe("exchangeBadges", () => {
  it("shows NSE then BSE, each once", showsNseThenBseEachOnce);
});
