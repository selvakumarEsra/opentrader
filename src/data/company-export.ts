/*
 * Export to Excel for the company page (specs/fundamentals-view.md REQ-FUND-VIEW-008): one sheet per section, the
 * values the page shows (derived lines included) as numbers, a missing value as an empty cell.
 *
 * The workbook is a minimal Office Open XML package written here: the app has no spreadsheet library and needs
 * only plain cells. Its zip entries are stored, not compressed, which every spreadsheet program reads.
 */
import type { Summary, Table } from "./company-fundamentals";

export type Cell = string | number | null;
export type Sheet = { name: string; rows: Cell[][] };

/** "Mar 2026" for a period end, "TTM" as is. */
export type PeriodLabel = (period: string) => string;

/** A statement table as sheet rows: the period headings, then each row's label and values. Percent rows hold
 *  the percentage (8 for 8 %), as the page shows them. */
export function tableSheet(name: string, t: Table, label: PeriodLabel): Sheet {
  return {
    name,
    rows: [
      ["", ...t.periods.map(label)],
      ...t.rows.map((r) => [r.label, ...r.values.map((v) => (v === null ? null : r.kind === "percent" ? round(v * 100, 0) : round(v, 2)))]),
    ],
  };
}

export function summarySheet(name: string, company: string, listing: string, s: Summary, label: PeriodLabel): Sheet {
  const year = s.balanceYear ? ` (${label(s.balanceYear)})` : "";
  return {
    name,
    rows: [
      ["Company", company],
      ["Listing", listing],
      ["Market Cap (₹ crore)", s.marketCap],
      ["Current Price (₹)", s.currentPrice],
      ["Face Value (₹)", s.faceValue],
      ["Stock P/E", s.pe === null ? null : round(s.pe, 1)],
      ["Net Profit (TTM, ₹ crore)", s.ttmNetProfit === null ? null : round(s.ttmNetProfit, 2)],
      [`Net Worth${year} (₹ crore)`, s.netWorth === null ? null : round(s.netWorth, 2)],
      [`Borrowings${year} (₹ crore)`, s.borrowings],
      [`Cash & Bank${year} (₹ crore)`, s.cashAndBank],
    ],
  };
}

const round = (v: number, d: number) => Number(v.toFixed(d));

const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

/** A1-style column letters: 0 → A, 26 → AA. */
export function columnName(i: number): string {
  let s = "";
  for (let n = i + 1; n > 0; n = Math.floor((n - 1) / 26)) s = String.fromCharCode(65 + ((n - 1) % 26)) + s;
  return s;
}

function sheetXml(sheet: Sheet): string {
  const rows = sheet.rows
    .map((cells, r) => {
      const cs = cells
        .map((c, i) => {
          const ref = `${columnName(i)}${r + 1}`;
          if (c === null || c === "") return "";
          if (typeof c === "number") return Number.isFinite(c) ? `<c r="${ref}"><v>${c}</v></c>` : "";
          return `<c r="${ref}" t="inlineStr"><is><t>${esc(c)}</t></is></c>`;
        })
        .join("");
      return `<row r="${r + 1}">${cs}</row>`;
    })
    .join("");
  return `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>${rows}</sheetData></worksheet>`;
}

/** Excel's sheet names: at most 31 characters, none of []:*?/\ . */
const sheetName = (n: string) => n.replace(/[[\]:*?/\\]/g, " ").slice(0, 31);

export function workbookFiles(sheets: Sheet[]): [string, string][] {
  const ns = 'xmlns="http://schemas.openxmlformats.org/package/2006/relationships"';
  return [
    [
      "[Content_Types].xml",
      `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>${sheets
        .map((_, i) => `<Override PartName="/xl/worksheets/sheet${i + 1}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>`)
        .join("")}</Types>`,
    ],
    ["_rels/.rels", `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<Relationships ${ns}><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>`],
    [
      "xl/workbook.xml",
      `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>${sheets
        .map((s, i) => `<sheet name="${esc(sheetName(s.name))}" sheetId="${i + 1}" r:id="rId${i + 1}"/>`)
        .join("")}</sheets></workbook>`,
    ],
    [
      "xl/_rels/workbook.xml.rels",
      `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<Relationships ${ns}>${sheets
        .map((_, i) => `<Relationship Id="rId${i + 1}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet${i + 1}.xml"/>`)
        .join("")}</Relationships>`,
    ],
    ...sheets.map((s, i): [string, string] => [`xl/worksheets/sheet${i + 1}.xml`, sheetXml(s)]),
  ];
}

const CRC_TABLE = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();

export function crc32(data: Uint8Array): number {
  let c = 0xffffffff;
  for (const b of data) c = CRC_TABLE[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

/** A zip archive of `files`, stored (no compression). */
export function zipStored(files: [string, string][]): Uint8Array {
  const enc = new TextEncoder();
  const parts: Uint8Array[] = [];
  const central: Uint8Array[] = [];
  let offset = 0;
  for (const [name, text] of files) {
    const nameB = enc.encode(name);
    const data = enc.encode(text);
    const crc = crc32(data);
    const local = new DataView(new ArrayBuffer(30));
    local.setUint32(0, 0x04034b50, true);
    local.setUint16(4, 20, true);
    local.setUint16(6, 0x0800, true); // UTF-8 names
    local.setUint16(8, 0, true); // stored
    local.setUint32(14, crc, true);
    local.setUint32(18, data.length, true);
    local.setUint32(22, data.length, true);
    local.setUint16(26, nameB.length, true);
    parts.push(new Uint8Array(local.buffer), nameB, data);
    const dir = new DataView(new ArrayBuffer(46));
    dir.setUint32(0, 0x02014b50, true);
    dir.setUint16(4, 20, true);
    dir.setUint16(6, 20, true);
    dir.setUint16(8, 0x0800, true);
    dir.setUint32(16, crc, true);
    dir.setUint32(20, data.length, true);
    dir.setUint32(24, data.length, true);
    dir.setUint16(28, nameB.length, true);
    dir.setUint32(42, offset, true);
    central.push(new Uint8Array(dir.buffer), nameB);
    offset += 30 + nameB.length + data.length;
  }
  const dirSize = central.reduce((a, b) => a + b.length, 0);
  const end = new DataView(new ArrayBuffer(22));
  end.setUint32(0, 0x06054b50, true);
  end.setUint16(8, files.length, true);
  end.setUint16(10, files.length, true);
  end.setUint32(12, dirSize, true);
  end.setUint32(16, offset, true);
  const all = [...parts, ...central, new Uint8Array(end.buffer)];
  const out = new Uint8Array(all.reduce((a, b) => a + b.length, 0));
  let at = 0;
  for (const p of all) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

export const XLSX_TYPE = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

/** The `.xlsx` workbook of the given sheets. */
export function companyWorkbook(sheets: Sheet[]): Blob {
  return new Blob([zipStored(workbookFiles(sheets)) as BlobPart], { type: XLSX_TYPE });
}
