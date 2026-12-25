import { describe, expect, it } from "vitest";
import { annualResults, balanceSheet, cashFlow, companyOf, quarterlyResults, ratios, statementsOf, summaryFigures } from "../company-fundamentals";
import { columnName, crc32, summarySheet, tableSheet, workbookFiles, zipStored } from "../company-export";
import { SAPTAK } from "./fixtures/company-saptak";

const label = (p: string) => (p === "TTM" ? p : new Date(`${p}T00:00:00Z`).toLocaleString("en-GB", { month: "short", year: "numeric", timeZone: "UTC" }));

function saptakSheets() {
  const s = statementsOf(SAPTAK, "consolidated");
  return [
    summarySheet("Summary", "Saptak Chem & Business Ltd", "BSE:506906", summaryFigures(companyOf(SAPTAK, "consolidated"), s), label),
    tableSheet("Quarters", quarterlyResults(s), label),
    tableSheet("Profit & Loss", annualResults(s), label),
    tableSheet("Balance Sheet", balanceSheet(s), label),
    tableSheet("Cash Flow", cashFlow(s), label),
    tableSheet("Ratios", ratios(s), label),
  ];
}

describe("Export to Excel", () => {
  it("names columns A1-style", () => {
    expect([0, 25, 26, 27, 701].map(columnName)).toEqual(["A", "Z", "AA", "AB", "ZZ"]);
  });

  it("checksums like zip", () => {
    expect(crc32(new TextEncoder().encode("123456789")).toString(16)).toBe("cbf43926");
  });

  // specs/fundamentals-view.md REQ-FUND-VIEW-008.A3
  it("has 6 sheets; P&L Sales for Mar 2018 is the number 1.33 and a missing value is an empty cell", () => {
    const files = workbookFiles(saptakSheets());
    const wb = files.find(([n]) => n === "xl/workbook.xml")![1];
    expect(wb.match(/<sheet /g)!.length).toBe(6);
    expect(wb).toContain('name="Profit &amp; Loss"');
    const pl = files.find(([n]) => n === "xl/worksheets/sheet3.xml")![1];
    // Row 2 is Sales; column C is the second year, Mar 2018.
    expect(pl).toContain('<c r="C2"><v>1.33</v></c>');
    const q = files.find(([n]) => n === "xl/worksheets/sheet2.xml")![1];
    // The first quarter (column B) has nothing stored: no cell at all.
    expect(q).not.toContain('r="B2"');
    expect(q).toContain("<t>Jun 2024</t>");
  });

  it("writes a zip whose entries are where the directory says", () => {
    const z = zipStored([["a.txt", "hello"]]);
    const v = new DataView(z.buffer);
    expect(v.getUint32(0, true)).toBe(0x04034b50);
    expect(v.getUint32(z.length - 22, true)).toBe(0x06054b50);
    expect(v.getUint32(z.length - 6, true)).toBe(30 + 5 + 5); // central directory offset
  });
});
