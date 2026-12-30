/* The Price card's data (specs/fundamentals-view.md REQ-FUND-004): its points and its value axis. */
import { describe, expect, it } from "vitest";
import { periodHeader, priceAxis, pricePoints } from "../derive";
import { saptak } from "./fixtures/saptak";

describe("Price card data", () => {
  it("rounds the value axis to about 5 gridlines from 0", () => {
    expect(priceAxis(44.03)).toEqual({ top: 50, ticks: [0, 10, 20, 30, 40, 50] });
    expect(priceAxis(7140)).toEqual({ top: 8000, ticks: [0, 2000, 4000, 6000, 8000] });
    expect(priceAxis(0.42)).toEqual({ top: 0.5, ticks: [0, 0.1, 0.2, 0.3, 0.4, 0.5] });
    expect(priceAxis(0)).toEqual({ top: 1, ticks: [0, 1] });
  });

  it("gives Saptak's stored year-end prices, oldest first, then Now", () => {
    const points = pricePoints(saptak, "standalone");
    expect(points.map((p) => (p.month === null ? "Now" : periodHeader(p.month)))).toEqual([
      "Mar 2018", "Mar 2019", "Mar 2020", "Mar 2021", "Mar 2022", "Mar 2023", "Mar 2024", "Mar 2025", "Mar 2026", "Now",
    ]);
    expect(points[points.length - 1].value).toBe(32.62);
  });
});
