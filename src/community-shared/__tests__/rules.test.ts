import { describe, expect, it, vi } from "vitest";

vi.mock("../../bindings", () => ({ commands: {} }));
import { backtestTags, chartEditable, emptyState, notAuthorText, snapshotCaption, stockMissing, thumbOn } from "../rules";
import { CommunityError } from "../../data/community/api";

// specs/hub-community.md
describe("what the Community's views show", () => {
  // REQ-COMC-009.A3
  it("the reader's own reply shows no active thumbs", () => {
    expect(thumbOn(true, true)).toBe(false);
    expect(thumbOn(false, true)).toBe(true);
    expect(thumbOn(false, false)).toBe(false);
  });

  // REQ-COMC-012.A2
  it("an idea's (or a backtest's) editor has no chart controls; an analysis's has", () => {
    expect(chartEditable("idea")).toBe(false);
    expect(chartEditable("backtest")).toBe(false);
    expect(chartEditable("analysis")).toBe(true);
  });

  // REQ-COMC-012.A3
  it("the edit page says only the author can edit, to anyone else", () => {
    expect(notAuthorText(true)).toBe("Only its author can edit this post.");
    expect(notAuthorText(false)).toBe("Sign in to edit your post.");
  });

  // REQ-COMC-016.A1
  it("a picture with no chart has no snapshot caption", () => {
    expect(snapshotCaption({ chart: null })).toBe(false);
    expect(snapshotCaption({ chart: { interval: "1D" } })).toBe(true);
    expect(snapshotCaption({ chart: { interval: "1D" } }, false)).toBe(false);
  });

  // REQ-COMC-015.A1
  it("a backtest card's tags say what each value is", () => {
    expect(backtestTags({ timeframe: "1 day", period: "5 years", stocks: 50, pooled: { long_trades: 10, short_trades: 0 } })).toEqual([
      { label: "Timeframe", value: "1 day" },
      { label: "Period", value: "5 years" },
      { label: "Stocks", value: "50" },
      { label: "Trades", value: "Long only" },
    ]);
  });

  // REQ-COMC-015.A3
  it("a stock file the hub doesn't have is a stock with no data", () => {
    expect(stockMissing(new CommunityError(404, "Not found.", { code: "not_found" }))).toBe(true);
    expect(stockMissing(new CommunityError(502, "Down.", {}))).toBe(false);
  });

  // REQ-COMC-017.A1, A2
  it("no 'nothing yet' while the answer is held back; the empty text once it came with nothing", () => {
    expect(emptyState(undefined)).toBe(false);
    expect(emptyState([])).toBe(true);
    expect(emptyState([1])).toBe(false);
  });
});
