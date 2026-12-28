/*
 * The filters follow the market picked in the Market pill (specs/screener-plugin-markets.md REQ-SCREEN-MKT-006).
 */
import { describe, expect, it } from "vitest";
import {
  COLUMN_BY_ID,
  filterConfig,
  filterOffered,
  filterOptions,
  marketFilters,
  type CheckboxFilter,
  type ConditionFilter,
  type Filter,
} from "../screener-catalog";
import { filterClauses, pillTexts, planScreen, unitOf } from "../screener-query";
import { screenerStore } from "../screener-store";

const INDIA = "zerodha:IN";
const def = (id: string) => COLUMN_BY_ID[id]!;
const presetNames = (id: string, market: "US" | "IN") => {
  const cfg = filterConfig(def(id), market);
  return cfg?.type === "Condition" ? (cfg.presets ?? []).map((p) => p.description) : [];
};
const filterOf = (id: string) => screenerStore.screen().filters.find((f) => f.left.id === id)!;
const setFilter = (f: Filter) => screenerStore.update((s) => ({ ...s, filters: s.filters.map((x) => (x.id === f.id ? f : x)) }));

function reqScreenMkt006A1() {
  expect(filterOptions(def("Index"), "US").map(([, name]) => name)).toEqual([
    "S&P 500", "NASDAQ 100", "NASDAQ Composite", "Russell 2000", "Dow Jones Industrial Average", "Russell 3000", "Russell 1000",
  ]);
  expect(presetNames("MarketCap", "US")).toEqual(["Mega", "Large", "Mid", "Small", "Micro", "Nano"]);
  expect(unitOf({ id: "MarketCap", params: {} }, "US")).toBe("USD");
  const cap: ConditionFilter = { id: "c", type: "Condition", left: { id: "MarketCap", params: {} }, operation: "between", target: "value", right: { left: 10e9, right: null } };
  expect(pillTexts(cap, "US").value).toContain("USD");
  // A plugin's USA has no index membership: no Index filter there.
  expect(filterOffered(def("Index"), "US-plugin")).toBe(false);
  expect(filterOffered(def("Segment"), "US")).toBe(false);
  expect(filterOffered(def("Instrument"), "US-plugin")).toBe(false);
}

function reqScreenMkt006A2() {
  expect(filterOptions(def("Index"), "IN").map(([, name]) => name)).toEqual([
    "NIFTY 50", "NIFTY Next 50", "NIFTY 100", "NIFTY 200", "NIFTY 500", "NIFTY Midcap 150", "NIFTY Smallcap 250", "SENSEX", "BSE 100", "BSE 500",
  ]);
  // Mkt cap: AMFI's categories, read from the row's category; no Mega, Micro or Nano.
  expect(filterOptions(def("MarketCap"), "IN")).toEqual([["large", "Large cap"], ["mid", "Mid cap"], ["small", "Small cap"]]);
  const large: CheckboxFilter = { id: "c", type: "CheckboxGroup", left: { id: "MarketCap", params: {} }, values: ["large"] };
  expect(filterClauses(large, "IN")).toEqual([{ left: "amfi_category", operation: "in_range", right: ["large"] }]);
  expect(filterOffered(def("Segment"), "IN")).toBe(true);
  expect(filterOffered(def("Instrument"), "IN")).toBe(true);
  expect(filterOptions(def("Segment"), "IN").map(([v]) => v)).toEqual(["NSE", "BSE", "SME"]);
  expect(filterOptions(def("Instrument"), "IN").map(([, l]) => l)).toEqual(["Equity", "ETF", "Bond / debenture", "REIT / InvIT", "Index"]);
  // Picking India shows Segment and Instrument as filters of the screen, after Index, once each.
  screenerStore.setType("stock");
  screenerStore.createNew("India's filters");
  screenerStore.setMarket(INDIA);
  const ids = screenerStore.screen().filters.map((f) => f.left.id);
  expect(ids.slice(ids.indexOf("Index"), ids.indexOf("Index") + 3)).toEqual(["Index", "Segment", "Instrument"]);
  screenerStore.setMarket(null);
  screenerStore.setMarket(INDIA);
  expect(screenerStore.screen().filters.filter((f) => f.left.id === "Segment")).toHaveLength(1);
}

function reqScreenMkt006A3() {
  screenerStore.setType("stock");
  screenerStore.createNew("Switch to India");
  const index = filterOf("Index") as CheckboxFilter;
  setFilter({ ...index, values: ["SPX"] });
  const price = filterOf("Price") as ConditionFilter;
  const p100: ConditionFilter = { ...price, operation: "aboveOrEqual", right: { value: 100 } };
  setFilter(p100);

  screenerStore.setMarket(INDIA);
  expect(screenerStore.screen().market).toBe(INDIA);
  // Index: S&P 500 is not one of India's indexes, so the value is cleared and the row says so.
  expect((filterOf("Index") as CheckboxFilter).values).toEqual([]);
  expect(screenerStore.cleared().has(index.id)).toBe(true);
  // Price ≥ 100 stays, read in INR.
  expect(filterOf("Price")).toEqual(p100);
  expect(screenerStore.cleared().has(price.id)).toBe(false);
  expect(pillTexts(filterOf("Price"), "IN").value).toContain("INR");
  // Picking India again changes nothing: the note stays until the filter is edited.
  screenerStore.setMarket(INDIA);
  expect(screenerStore.cleared().has(index.id)).toBe(true);
  // Editing the Index filter takes the note away.
  setFilter({ ...(filterOf("Index") as CheckboxFilter), values: ["NIFTY_50"] });
  expect(screenerStore.cleared().has(index.id)).toBe(false);
  // Back on USA: India's index is cleared in turn, Price stays.
  screenerStore.setMarket(null);
  expect(screenerStore.screen().market).toBeUndefined();
  expect((filterOf("Index") as CheckboxFilter).values).toEqual([]);
  expect(filterOf("Price")).toEqual(p100);
}

function reqScreenMkt006A4() {
  screenerStore.setType("stock");
  screenerStore.createNew("India saved");
  screenerStore.setMarket(INDIA);
  // India's Mkt cap is its categories: the US range filter became one.
  expect(filterOf("MarketCap").type).toBe("CheckboxGroup");
  setFilter({ ...(filterOf("MarketCap") as CheckboxFilter), values: ["large"] });
  setFilter({ ...(filterOf("Segment") as CheckboxFilter), values: ["NSE"] });
  setFilter({ ...(filterOf("Index") as CheckboxFilter), values: ["NIFTY_50", "SENSEX"] });
  screenerStore.save();
  const id = screenerStore.savedId()!;
  const before = screenerStore.screen();

  screenerStore.createNew("Another screen");
  expect(screenerStore.screen().market).toBeUndefined();
  screenerStore.open(id);
  expect(screenerStore.screen().market).toBe(INDIA);
  expect(screenerStore.screen().filters).toEqual(before.filters);
  expect((filterOf("Segment") as CheckboxFilter).values).toEqual(["NSE"]);
  expect(screenerStore.unsaved()).toBe(false);
}

function aValueTheShownMarketLacksIsNotApplied() {
  screenerStore.setType("stock");
  screenerStore.createNew("India, plugin off");
  screenerStore.setMarket(INDIA);
  setFilter({ ...(filterOf("Index") as CheckboxFilter), values: ["NIFTY_50"] });
  const screen = screenerStore.screen();
  const known = () => true;
  // Its plugin on: NIFTY 50 is applied.
  expect(planScreen(screen, known, null).filter.some((c) => c.left === "indexes")).toBe(true);
  // Its plugin off, the panel shows USA: NIFTY 50 is not applied, and the screen still holds it.
  expect(planScreen({ ...screen, market: undefined }, known, null).filter.some((c) => c.left === "indexes")).toBe(false);
  expect((filterOf("Index") as CheckboxFilter).values).toEqual(["NIFTY_50"]);
}

describe("REQ-SCREEN-MKT-006: the filters offer the chosen market's own choices", () => {
  it("REQ-SCREEN-MKT-006.A1 USA keeps its Index list and Mkt cap bands in USD", reqScreenMkt006A1);
  it("REQ-SCREEN-MKT-006.A2 India offers its index list, AMFI's bands, Segment and Instrument", reqScreenMkt006A2);
  it("REQ-SCREEN-MKT-006.A3 switching to India clears the S&P 500 value and keeps Price ≥ 100, in INR", reqScreenMkt006A3);
  it("REQ-SCREEN-MKT-006.A4 a saved India screen reopens with its India filter values", reqScreenMkt006A4);
  it("REQ-SCREEN-MKT-006 a value the market shown lacks (its plugin off) is not applied, nor lost", aValueTheShownMarketLacksIsNotApplied);
});

/** REQ-UPS-019: upstream's fields of the US gateway table are the USA market's filters only, and a USA screen does
 *  not gain them as empty filters. */
describe("REQ-UPS-019 US-only screener fields", () => {
  const usOnly = ["PriceAvgVolume", "ChangeFromOpenAbs", "Listing", "IPOOfferDate", "Macd", "AltmanZScore"];
  it("REQ-UPS-019.A1 India and a plugin's USA do not offer them as filters", () => {
    for (const id of usOnly) {
      expect(filterOffered(def(id), "IN")).toBe(false);
      expect(filterOffered(def(id), "US-plugin")).toBe(false);
    }
  });
  it("REQ-UPS-019.A2 the USA offers them, and adds none of them to a screen", () => {
    for (const id of usOnly) expect(filterOffered(def(id), "US")).toBe(true);
    const { filters } = marketFilters([], "US");
    expect(filters.filter((f) => usOnly.includes(f.left.id))).toEqual([]);
  });
});
