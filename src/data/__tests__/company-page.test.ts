import { describe, expect, it } from "vitest";
import { companyHeaderName, exchangeBadges, failureNote, nameOpensCompany } from "../company-page";

// specs/fundamentals-view.md REQ-FUND-VIEW-012.A1, A3, A4
function showsNseThenBseEachOnce() {
  expect(exchangeBadges(["NSE", "BSE"])).toEqual(["NSE", "BSE"]);
  expect(exchangeBadges(["BSE", "NSE"])).toEqual(["NSE", "BSE"]);
  expect(exchangeBadges(["BSE"])).toEqual(["BSE"]);
  expect(exchangeBadges(["BSE", "BSE", "XNYS"])).toEqual(["BSE"]);
  expect(exchangeBadges([])).toEqual([]);
  expect(exchangeBadges(undefined)).toEqual([]);
}

describe("exchangeBadges", () => {
  it("shows NSE then BSE, each once", showsNseThenBseEachOnce);
});

// The page's source, to check what it does not have (REQ-FUND-VIEW-003.A6).
const pageSource = Object.values(
  import.meta.glob("../../window/company/CompanyPage.tsx", { query: "?raw", import: "default", eager: true }) as Record<string, string>,
)[0];
const raw = (g: Record<string, unknown>) => Object.values(g)[0] as string;
const marketsSource = raw(import.meta.glob("../../window/markets/MarketsDialog.tsx", { query: "?raw", import: "default", eager: true }));
const menuSource = raw(import.meta.glob("../../window/shell/MainMenu.tsx", { query: "?raw", import: "default", eager: true }));

// specs/fundamentals-view.md REQ-FUND-VIEW-003.A2
function reqFundView003A2() {
  expect(nameOpensCompany("IN")).toBe(true);
  // USA (the app's own market, no plugin market) and the others: the name is plain text, a click picks the chart.
  expect(nameOpensCompany(null)).toBe(false);
  expect(nameOpensCompany(undefined)).toBe(false);
  expect(nameOpensCompany("US")).toBe(false);
  expect(nameOpensCompany("GB")).toBe(false);
}

// specs/fundamentals-view.md REQ-FUND-VIEW-003.A4
function reqFundView003A4() {
  const codes = ["not_configured", "token_rejected", "no_data", "market_not_enabled", "unavailable"];
  const notes = codes.map((code) => failureNote({ code, detail: code === "unavailable" ? "503 busy: try later" : null }));
  expect(new Set(notes.map((n) => n.text)).size).toBe(codes.length);
  expect(notes[0].text).toContain("Settings");
  expect(notes[0].settings).toBe("primary");
  expect(notes[1].text).toContain("refused the token");
  expect(notes[2].text).toContain("No fundamentals stored");
  expect(notes[3].text).toContain("Indian companies only");
  expect(notes[4].reference).toBe("503 busy: try later");
  expect(notes.slice(0, 4).every((n) => n.reference === null)).toBe(true);
}

// specs/fundamentals-view.md REQ-FUND-VIEW-003.A5
function reqFundView003A5() {
  const opened = { listing: "NSE:POLYCAB", name: "Polycab India Ltd" };
  // While loading, the header has the screener row's name; the hub's once it answers.
  expect(companyHeaderName(undefined, opened)).toBe("Polycab India Ltd");
  expect(companyHeaderName(null, opened)).toBe("Polycab India Ltd");
  expect(companyHeaderName("POLYCAB INDIA LTD", opened)).toBe("POLYCAB INDIA LTD");
  // Each section shows its loading state until the data is there: the Summary, the chart, and the tables (one
  // builder for the five of them).
  expect(pageSource.match(/fallback={<div class="ot-company-loading/g)?.length).toBe(3);
  expect(pageSource).toMatch(/ot-company-summary-loading/);
}

// specs/fundamentals-view.md REQ-FUND-VIEW-003.A6
function reqFundView003A6() {
  expect(pageSource).not.toContain("company-back");
  expect(pageSource).not.toContain("Escape");
  expect(pageSource).not.toContain("onKeyDown");
}

// specs/fundamentals-view.md REQ-FUND-VIEW-014.A2: signed out with no pasted token, the page offers Sign in; the
// Markets list too, and the main menu offers Markets in both builds.
function reqFundView014A2() {
  const n = failureNote({ code: "signed_out", detail: null });
  expect(n.text).toBe("Sign in to your market data hub to see company fundamentals.");
  expect(n.signIn).toBe(true);
  expect(n.settings).toBeNull();
  expect(failureNote({ code: "not_configured", detail: null }).signIn).toBeFalsy();
  expect(pageSource).toContain('data-name="company-sign-in"');
  expect(marketsSource).toContain('data-name="markets-sign-in"');
  expect(menuSource).toMatch(/out\.push\(\{ label: "Markets"/);
  expect(menuSource).not.toMatch(/if \(desktop\) out\.push\(\{ label: "Markets"/);
}

describe("company page", () => {
  it("REQ-FUND-VIEW-003.A2: only India's names open the company page", reqFundView003A2);
  it("REQ-FUND-VIEW-003.A4: each outcome has its own message", reqFundView003A4);
  it("REQ-FUND-VIEW-003.A5: loading shows the row's name and a loading state per section", reqFundView003A5);
  it("REQ-FUND-VIEW-003.A6: no back link and no Esc close", reqFundView003A6);
  it("REQ-FUND-VIEW-014.A2: signed out offers Sign in, and Markets is in both builds", reqFundView014A2);
});
