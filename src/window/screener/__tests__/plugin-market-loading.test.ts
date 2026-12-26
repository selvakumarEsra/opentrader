/*
 * A plugin market whose rows come with an error, and filters on fields its rows do not hold
 * (specs/screener-plugin-markets.md REQ-SCREEN-MKT-002.A5, A6).
 */
import { describe, expect, it } from "vitest";
import { defaultScreen, marketFilters, type CheckboxFilter, type ConditionFilter, type Filter, type Screen } from "../../../data/screener-catalog";
import { planScreen } from "../../../data/screener-query";
import { firstLoad } from "../scan-controller";

const INDIA = "zerodha:IN";
/** The fields a plugin market's catalog lists, and those its rows hold. */
const known = new Set(["type", "close", "change", "volume", "indexes", "name", "description", "currency", "blbr.signed", "blbr.count"]);
const heldFields = new Set(["type", "close", "change", "volume", "name", "description", "currency"]);
const has = (f: string) => known.has(f);
const held = (f: string) => heldFields.has(f);

const withFilters = (s: Screen, edit: (f: Filter) => Filter): Screen => ({ ...s, filters: s.filters.map(edit) });

function rowsWithAnErrorLoadTheTable() {
  // The first update with rows loads the table, even when the plugin's quote refresh failed.
  expect(firstLoad(false, { updatedMs: 1_766_000_000_000, complete: true, error: "Kite login: no request token" })).toEqual({ first: true, skip: false });
  // Before any rows: nothing loads yet, and an error is skipped.
  expect(firstLoad(false, { updatedMs: null, complete: false, error: "no answer" })).toEqual({ first: false, skip: true });
  // Once loaded, a later error keeps the rows shown.
  expect(firstLoad(true, { updatedMs: 1_766_000_010_000, complete: true, error: "Kite login: no request token" })).toEqual({ first: false, skip: true });
  expect(firstLoad(true, { updatedMs: 1_766_000_010_000, complete: true, error: null })).toEqual({ first: false, skip: false });
}

function aFilterTheRowsDoNotHoldMatchesNothing() {
  const india = defaultScreen("India");
  const base: Screen = { ...india, market: INDIA, filters: marketFilters(india.filters, "IN").filters };
  const nifty = withFilters(base, (f) => (f.left.id === "Index" ? ({ ...(f as CheckboxFilter), values: ["NIFTY_50"] }) : f));
  const id = nifty.filters.find((f) => f.left.id === "Index")!.id;
  const plan = planScreen(nifty, has, null, held);
  // The catalog knows `indexes`, but India's rows hold none: the plan matches nothing and names the filter.
  expect(plan.unheld).toEqual([id]);
  expect(plan.tickers).toEqual([]);
  expect(plan.filter.some((c) => c.left === "indexes")).toBe(false);

  // A field the catalog does not know at all (India's Segment) is not held either.
  const seg = withFilters(base, (f) => (f.left.id === "Segment" ? ({ ...(f as CheckboxFilter), values: ["NSE"] }) : f));
  expect(planScreen(seg, has, null, held).unheld).toHaveLength(1);

  // A filter on a held field is applied, and a watchlist scope is kept.
  const price = withFilters(base, (f) => (f.left.id === "Price" ? ({ ...(f as ConditionFilter), operation: "aboveOrEqual", right: { value: 100 } }) : f));
  const p = planScreen(price, has, ["NSE:RELIANCE"], held);
  expect(p.unheld).toEqual([]);
  expect(p.tickers).toEqual(["NSE:RELIANCE"]);
  expect(p.filter).toContainEqual({ left: "close", operation: "egreater", right: 100 });

  // The app's USA (no `held`): every known field is sent, as before.
  const us = withFilters(defaultScreen("USA"), (f) => (f.left.id === "Index" ? ({ ...(f as CheckboxFilter), values: ["SPX"] }) : f));
  const u = planScreen(us, has, null);
  expect(u.unheld).toEqual([]);
  expect(u.filter.some((c) => c.left === "indexes")).toBe(true);
}

describe("REQ-SCREEN-MKT-002: a plugin market's rows and fields", () => {
  it("REQ-SCREEN-MKT-002.A5 rows that come with an error still load the table (no endless wheel)", rowsWithAnErrorLoadTheTable);
  it("REQ-SCREEN-MKT-002.A6 a filter on a field the rows do not hold matches nothing and is named", aFilterTheRowsDoNotHoldMatchesNothing);
});
