import { describe, expect, it } from "vitest";
import catalogue from "../usage-catalogue.v1.json";
import { COLUMNS, COLUMN_SETS } from "../screener-catalog";

// REQ-USEC-004: the app's filter is the hub's catalogue (webapp/internal/appevents/catalogue.v1.json there).
describe("the usage events catalogue", () => {
  it("is the hub's file, when the hub checkout is next to this one", async () => {
    // @ts-expect-error node builtin
    const fs = await import("node:fs");
    const hubFile = new URL("../../../../../market-data-hub-supertrader/webapp/internal/appevents/catalogue.v1.json", import.meta.url);
    if (!fs.existsSync(hubFile)) return;
    expect(JSON.parse(fs.readFileSync(hubFile, "utf8"))).toEqual(catalogue);
  });

  it("names every screener field and column set the app's screener_changed events can carry", () => {
    // The Indian listing fields (Segment, Instrument) and the Blbr screen's columns are in the hub's catalogue too.
    const fields = new Set(catalogue.lists.screener_field);
    const missing = [...COLUMNS.map((c) => c.id), ...COLUMN_SETS.map((s) => s.id)].filter((id) => !fields.has(id));
    expect(missing).toEqual([]);
    for (const id of ["Segment", "Instrument", "Blbr", "BlbrSince", "BlbrBull", "BlbrBear", "BlbrBullPct", "BlbrBearPct"]) expect(fields.has(id), id).toBe(true);
  });

  it("live_offer_sign_in carries no provider", () => {
    expect(Object.keys(catalogue.events.live_offer_sign_in)).toEqual(["outcome", "beta"]);
  });
});
