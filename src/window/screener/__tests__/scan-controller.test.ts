import { describe, expect, it, vi } from "vitest";
import { createRoot } from "solid-js";

const scans: { range: [number, number] }[] = [];
vi.mock("../../../data/screener-api", () => ({
  screenerScan: (req: { range: [number, number] }) => {
    scans.push(req);
    const [from, to] = req.range;
    const rows = Array.from({ length: Math.min(to, 250) - from }, (_, i) => ({ s: `NSE:S${from + i}`, d: [] }));
    return Promise.resolve({ totalCount: 250, rows });
  },
}));

const { createScanController } = await import("../scan-controller");
const tick = () => new Promise((r) => setTimeout(r, 0));

describe("scan controller", () => {
  /** specs/india-hub-market.md REQ-INHUB-012.A6: the hub's India market is told the rows on screen, not the page. */
  it("gives the tickers of the rows on screen", async () => {
    await createRoot(async (dispose) => {
      const plan = () => ({ fields: ["close"], filter: [], sort: null, tickers: null }) as never;
      const ctl = createScanController(plan, () => "hub:IN");
      ctl.setVisible(0, 4);
      await tick();
      expect(ctl.visibleTickers()).toEqual(["NSE:S0", "NSE:S1", "NSE:S2", "NSE:S3", "NSE:S4"]);
      // scrolled into the next page: rows not loaded yet are left out until their page is in
      ctl.setVisible(98, 102);
      expect(ctl.visibleTickers()).toEqual(["NSE:S98", "NSE:S99"]);
      await tick();
      await tick();
      expect(ctl.visibleTickers()).toEqual(["NSE:S98", "NSE:S99", "NSE:S100", "NSE:S101", "NSE:S102"]);
      expect(scans.map((s) => s.range)).toEqual([[0, 100], [100, 200]]);
      dispose();
    });
  });
});
