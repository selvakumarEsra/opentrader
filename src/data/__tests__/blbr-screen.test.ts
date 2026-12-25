import { describe, expect, it } from "vitest";
import { BLBR_MARKET, COLUMN_BY_ID, TREND_COLUMN_ID, columnForType, columnSets, emptyFilter, newScreen, popularScreens, type ConditionFilter } from "../screener-catalog";
import { filterClauses, pillTexts, planScreen } from "../screener-query";
import { formatCell } from "../screener-format";
import { screenerStore } from "../screener-store";

const TREND = { id: TREND_COLUMN_ID, params: {} };

/** A Trend filter: its series, condition and count. */
function trend(series: ConditionFilter["series"], operation: ConditionFilter["operation"], right: ConditionFilter["right"]): ConditionFilter {
  return { ...(emptyFilter(TREND) as ConditionFilter), series, operation, right };
}

function trendCellsAreBadges() {
  expect(formatCell("trend", 9, null)).toEqual({ text: "Bl9", tone: "up", badge: true });
  expect(formatCell("trend", -2, null)).toEqual({ text: "Br2", tone: "down", badge: true });
  expect(formatCell("trend", null, null).text).toBe("—");
}

function trendSitsAfterChange() {
  const overview = columnSets("blbr").find((s) => s.id === "overview")!.columns.map((c) => c.id);
  expect(overview.slice(0, 5)).toEqual(["Price", "Change", TREND_COLUMN_ID, "BlbrSince", "Volume"]);
  // The Stock Screener shows no Trend unless added; it may add it, the ETF Screener may not.
  expect(columnSets("stock").some((s) => s.columns.some((c) => c.id === TREND_COLUMN_ID))).toBe(false);
  expect(columnForType(COLUMN_BY_ID[TREND_COLUMN_ID], "stock")).toBe(true);
  expect(columnForType(COLUMN_BY_ID[TREND_COLUMN_ID], "etf")).toBe(false);
}

function filtersMatchBySeriesAndCount() {
  expect(filterClauses(trend("bl", "above", { value: 5 }))).toEqual([
    { left: "blbr.signed", operation: "egreater", right: 1 },
    { left: "blbr.count", operation: "greater", right: 5 },
  ]);
  expect(filterClauses(trend("br", "below", { value: 3 }))).toEqual([
    { left: "blbr.signed", operation: "eless", right: -1 },
    { left: "blbr.count", operation: "less", right: 3 },
  ]);
  expect(filterClauses(trend(undefined, "aboveOrEqual", { value: 4 }))).toEqual([{ left: "blbr.count", operation: "egreater", right: 4 }]);
  expect(filterClauses(trend("bl", "between", { left: 2, right: 4 }))).toEqual([
    { left: "blbr.signed", operation: "egreater", right: 1 },
    { left: "blbr.count", operation: "in_range", right: [2, 4] },
  ]);
  // A series without a count is no filter (Reset leaves the pill empty).
  expect(filterClauses(trend("bl", "above", { value: null }))).toEqual([]);
}

function pillsReadTheirCondition() {
  expect(pillTexts(trend("bl", "above", { value: 5 }))).toMatchObject({ primary: "BL", value: "5", icon: "above" });
  expect(pillTexts(trend(undefined, "aboveOrEqual", { value: 4 }))).toMatchObject({ primary: "Trend", value: "4", icon: "aboveOrEqual" });
  expect(pillTexts(emptyFilter(TREND)!)).toEqual({ primary: "Trend", value: null });
}

function aNewBlbrScreenOpensOnIndia() {
  const s = newScreen("blbr");
  expect([s.type, s.market, s.filters[0].left.id]).toEqual(["blbr", BLBR_MARKET, TREND_COLUMN_ID]);
  expect(popularScreens("blbr")).toEqual([]);
  // The plan sends the Trend field when the market gives it.
  const plan = planScreen(s, (f) => f !== "nothing", null);
  expect(plan.fields).toContain("blbr.signed");
}

function theBlbrScreenKeepsItsOwnScreen() {
  screenerStore.setType("blbr");
  screenerStore.createNew("Blbr one");
  screenerStore.update((s) => ({ ...s, filters: [trend("bl", "above", { value: 5 }), ...s.filters.slice(1)] }));
  screenerStore.setType("stock");
  expect(screenerStore.blbr()).toBe(false);
  expect(screenerStore.typeScreens().some((x) => x.screen.title === "Blbr one")).toBe(false);
  screenerStore.setType("blbr");
  expect(screenerStore.blbr()).toBe(true);
  expect((screenerStore.screen().filters[0] as ConditionFilter).series).toBe("bl");
  expect(screenerStore.typeScreens().map((x) => x.screen.title)).toContain("Blbr one");
  screenerStore.setType("stock");
}

describe("the Blbr screen", () => {
  it("shows a Trend as a green Bl or red Br badge, else a dash (REQ-BLBR-004.A1)", trendCellsAreBadges);
  it("places Trend after Chg %, not in the Stock Screener's sets (REQ-BLBR-004.A2)", trendSitsAfterChange);
  it("filters by series and count (REQ-BLBR-005.A1/A2/A3)", filtersMatchBySeriesAndCount);
  it("reads a Trend pill as its condition (REQ-BLBR-005)", pillsReadTheirCondition);
  it("opens a new screen on India with a Trend pill (REQ-BLBR-003)", aNewBlbrScreenOpensOnIndia);
  it("keeps its own current and saved screens (REQ-BLBR-003.A1/A2)", theBlbrScreenKeepsItsOwnScreen);
});
