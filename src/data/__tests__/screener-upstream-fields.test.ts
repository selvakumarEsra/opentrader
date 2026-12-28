/**
 * specs/upstream-sync.md REQ-UPS-019: upstream's screener field additions (2f5fca6d to 46ccda58, fde8b61e) come from
 * the US gateway's table: the USA market's filters only, columns only where a table has them, and the fork's Blbr
 * fields kept beside them.
 */
import { describe, expect, it } from "vitest";
import { BLBR_COLUMNS, BLBR_COLUMN_SETS, COLUMN_BY_ID, columnForType, fieldOf, filterOffered, isOffered } from "../screener-catalog";

/** The columns those commits added to the catalog (diff of its ids, upstream 2f5fca6d^ to fde8b61e). */
const UPSTREAM_NEW = [
  "Aroon", "BollingerBands", "ChangeFromOpenAbs", "Country", "DirectionalMovementIndex", "FloatShares", "IchimokuCloud",
  "IPODealAmount", "IPOOfferDate", "IPOOfferPrice", "IPOOfferPricePerformance", "LastTradeTime", "Listing",
  "PriceAvgVolume", "SharesFloat", "SymbolType", "TotalSharesOutstanding",
];
const def = (id: string) => COLUMN_BY_ID[id]!;
/** Every field those columns read, whatever their parameters. */
const US_FIELDS = new Set(
  UPSTREAM_NEW.flatMap((id) => {
    const d = def(id);
    const own = [d.field, fieldOf({ id, params: {} })];
    return [...own, ...(d.params ?? []).flatMap((p) => p.options.map((o) => o.field))].filter((f): f is string => !!f);
  }),
);

describe("REQ-UPS-019 upstream's US-only screener fields", () => {
  it("REQ-UPS-019.A1 the India market lists none of them as a filter, nor as a column its table cannot fill", () => {
    for (const id of UPSTREAM_NEW) {
      expect(def(id), id).toBeDefined();
      expect(filterOffered(def(id), "IN"), id).toBe(false);
      expect(filterOffered(def(id), "US-plugin"), id).toBe(false);
      // The India table has the common fields, not these: the column is not offered (columns follow the rows' fields).
      expect(isOffered(def(id), (f) => !US_FIELDS.has(f)), id).toBe(false);
    }
  });

  it("REQ-UPS-019.A2 the US gateway market lists every one of them as a filter", () => {
    for (const id of UPSTREAM_NEW) expect(filterOffered(def(id), "US"), id).toBe(true);
  });

  it("REQ-UPS-019.A3 the Blbr fields are still listed for every market, as before the merge (0.4.42)", () => {
    expect(BLBR_COLUMNS.map((c) => c.id)).toEqual(["Blbr", "BlbrSince", "BlbrBull", "BlbrBear", "BlbrBullPct", "BlbrBearPct"]);
    for (const c of BLBR_COLUMNS) {
      for (const m of ["IN", "US-plugin", "US"] as const) expect(filterOffered(c, m), `${c.id} ${m}`).toBe(true);
      expect(columnForType(c, "blbr")).toBe(true);
      expect(columnForType(c, "stock")).toBe(true);
      expect(isOffered(c, (f) => f.startsWith("blbr."))).toBe(true);
    }
    // The Blbr screen's column sets hold the Trend and its age.
    for (const set of BLBR_COLUMN_SETS) expect(set.columns.map((c) => c.id)).toEqual(expect.arrayContaining(["Blbr", "BlbrSince"]));
  });
});
