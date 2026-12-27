#!/usr/bin/env node
/*
 * The browser version's company page in a real headless Chrome (specs/fundamentals-view.md REQ-FUND-VIEW-014.A5), on
 * the guide environment of env.mjs started with GUIDE_OWNER_SESSION=1, against the hub's e2e stack holding real
 * companies' fundamentals (scripts/e2e-hub/seed-fundamentals.sh):
 *
 * - the owner (the stack's admin, its MDH_SCREENER_OWNERS) opens NSE:ABB from the main menu's Markets and from the
 *   Stock Screener's India row; Summary, Profit & Loss, Balance Sheet and Quarters show the hub's values, and the
 *   Consolidated / Standalone switch changes them;
 * - a signed-in user who is not the owner sees the not-available states.
 *
 * The expected values are read from the stack's ClickHouse (GUIDE_CH, default http://127.0.0.1:25123).
 * Screenshots go to $GUIDE_WORK/check-company/.
 *
 *   GUIDE_WORK=<the env's folder> node check-company.mjs
 */
import fs from "node:fs";
import path from "node:path";
import { openApp } from "./browser.mjs";
import { BASE } from "./state.mjs";

const WORK = process.env.GUIDE_WORK;
const CH = process.env.GUIDE_CH ?? "http://127.0.0.1:25123";
const LISTING = process.env.GUIDE_COMPANY ?? "NSE:ABB";
const OUT = path.join(WORK, "check-company");
fs.mkdirSync(OUT, { recursive: true });
const results = [];
const check = (ok, what, detail = "") => {
  results.push(ok);
  console.log(`  ${ok ? "ok  " : "FAIL"} ${what}${ok ? "" : `  ${String(detail).slice(0, 400)}`}`);
};

// ── the hub's values, read where the hub reads them ──
const ch = async (q) => (await (await fetch(`${CH}/`, { method: "POST", body: `${q} FORMAT JSON` })).json()).data;
const [exchange, symbol] = LISTING.split(":");
const mic = exchange === "NSE" ? "XNSE" : "XBOM";
const [{ lid }] = await ch(`SELECT toString(dictGet('market_data_hub.listing_by_symbol', 'listing_id', ('${mic}', '${symbol}'))) AS lid`);
const latest = async (basis, statement, item) =>
  (await ch(`SELECT value, toString(period_end) AS p FROM market_data_hub.fundamentals_financials FINAL WHERE listing_id = ${lid}
      AND basis = '${basis}' AND statement = '${statement}' AND item = '${item}' ORDER BY period_end DESC LIMIT 1`))[0];
const company = async (basis) => (await ch(`SELECT company_name, market_cap FROM market_data_hub.fundamentals_company FINAL WHERE listing_id = ${lid} AND basis = '${basis}'`))[0];
const want = {};
for (const basis of ["consolidated", "standalone"]) {
  want[basis] = {
    company: await company(basis),
    sales: await latest(basis, "results_annual", "sales"),
    quarterSales: await latest(basis, "results_quarterly", "sales"),
    reserves: await latest(basis, "balance_sheet", "reserves"),
  };
}
if (!want.consolidated.company) {
  console.log(`check-company: no fundamentals for ${LISTING} in the stack (scripts/e2e-hub/seed-fundamentals.sh): skipped`);
  process.exit(3);
}
const two = (v) => Number(v).toLocaleString("en-GB", { minimumFractionDigits: 2, maximumFractionDigits: 2 });

// ── the owner ──
let { browser, page, origin } = await openApp({ work: WORK, scale: 1, session: "owner-session.json", profile: "profile-owner" });
page.setDefaultTimeout(20000);
const shot = (name) => page.screenshot({ path: path.join(OUT, `${name}.png`) });
const fresh = async () => {
  await page.goto(`${origin}/`, { waitUntil: "domcontentloaded" });
  await page.evaluate((v) => {
    localStorage.clear();
    for (const [k, x] of Object.entries(v)) localStorage.setItem(k, typeof x === "string" ? x : JSON.stringify(x));
  }, BASE);
  await page.reload({ waitUntil: "load" });
  await page.waitForTimeout(4000);
};
const openMarkets = async () => {
  await page.locator("[data-qa-id=main-menu-button]").first().click();
  await page.waitForTimeout(300);
  await page.getByText("Markets", { exact: true }).first().click();
  await page.waitForTimeout(2500);
};
const sectionText = (id) => page.locator(`[data-section="${id}"]`).first().innerText().catch(() => "");
const rowOf = (text, label) => (text.split("\n").find((l) => l.startsWith(label)) ?? "").replace(/\t/g, " ");

await fresh();
await openMarkets();
const list = (await page.locator("[data-name=markets-company]").allInnerTexts().catch(() => [])).join(" | ");
const count = await page.locator(".scr-open-list").first().innerText().catch(() => "");
check(list.includes(want.consolidated.company.company_name) && /\d+ compan/i.test(count), "owner: Markets › India lists the hub's companies", `${count.slice(0, 40)} ${list.slice(0, 300)}`);
await shot("1-markets-owner");
await page.locator("[data-name=markets-company]", { hasText: want.consolidated.company.company_name }).first().click();
await page.locator("[data-name=company-page] h1").first().waitFor();
await page.waitForTimeout(2500);
const head = await page.locator("[data-name=company-page]").first().innerText();
check(head.includes(want.consolidated.company.company_name), `owner: Markets opens ${LISTING}'s company page`, head.slice(0, 200));
const summary = await sectionText("summary");
check(summary.replace(/\s+/g, " ").includes(`₹ ${two(want.consolidated.company.market_cap)} Cr`), "Summary: Market Cap is the hub's", `${two(want.consolidated.company.market_cap)} | ${summary.slice(0, 300)}`);
const pl = await sectionText("pl");
check(rowOf(pl, "Sales").includes(two(want.consolidated.sales.value)), `Profit & Loss: Sales ${want.consolidated.sales.p} is the hub's (consolidated)`, `${two(want.consolidated.sales.value)} | ${rowOf(pl, "Sales")}`);
const bs = await sectionText("bs");
check(rowOf(bs, "Reserves").includes(two(want.consolidated.reserves.value)), "Balance Sheet: Reserves is the hub's", `${two(want.consolidated.reserves.value)} | ${rowOf(bs, "Reserves")}`);
const qs = await sectionText("quarters");
check(rowOf(qs, "Sales").includes(two(want.consolidated.quarterSales.value)), "Quarters: the latest quarter's Sales is the hub's", `${two(want.consolidated.quarterSales.value)} | ${rowOf(qs, "Sales")}`);
await shot("2-company-consolidated");
// Consolidated / Standalone
await page.locator("[data-name=company-basis]").first().click();
await page.waitForTimeout(800);
const plS = await sectionText("pl");
check(
  /Standalone Figures/.test(plS) && rowOf(plS, "Sales").includes(two(want.standalone.sales.value)),
  "View Standalone shows the hub's standalone values",
  `${two(want.standalone.sales.value)} | ${rowOf(plS, "Sales")}`,
);
await shot("3-company-standalone");

// From the Stock Screener's India row: the stock's name opens (or switches to) its company tab.
await fresh();
await page.getByRole("button", { name: "Screeners" }).first().click();
await page.waitForTimeout(2500);
await page.locator(".scr-pill--market .scr-pill-main").first().click();
await page.waitForTimeout(500);
await page.getByText("India", { exact: true }).last().click();
await page.waitForTimeout(5000);
const nameCell = page.locator(".is-company-link", { hasText: new RegExp(`^${symbol}$|${want.consolidated.company.company_name.split(" ")[0]}`, "i") }).first();
if (await nameCell.count()) {
  await nameCell.click();
  await page.locator("[data-name=company-page] h1").first().waitFor().catch(() => {});
  await page.waitForTimeout(2500);
  const t = await page.locator("[data-name=company-page]").first().innerText().catch(() => "");
  check(t.includes(want.consolidated.company.company_name) && rowOf(t, "Sales").length > 0, `owner: the Screener's India row opens ${LISTING}'s company page`, t.slice(0, 200));
} else {
  const rows = await page.locator("body").innerText();
  console.log(`  note ${LISTING} is not a row of the hub's India screener state on this stack (it has no bars): the row link is checked on NSE:RELIANCE`);
  const rel = page.locator(".is-company-link").first();
  check((await rel.count()) > 0, "screener: India names are links to the company page", rows.slice(0, 200));
  if (await rel.count()) {
    await rel.click();
    await page.locator("[data-name=company-page]").first().waitFor().catch(() => {});
    await page.waitForTimeout(2500);
    const t = await page.locator("[data-name=company-page]").first().innerText().catch(() => "");
    check(/Reliance Industries/i.test(t), "owner: the Screener's India row opens the company page (the stack's seeded RELIANCE)", t.slice(0, 200));
  }
}
await shot("4-screener-row");
await browser.close();

// ── a signed-in user who is not the owner ──
({ browser, page, origin } = await openApp({ work: WORK, scale: 1, session: "session.json", profile: "profile-user" }));
page.setDefaultTimeout(20000);
await fresh();
await openMarkets();
const none = await page.locator("[data-name=markets-failure-no_data]").first().innerText().catch(() => "");
check(/No companies with stored fundamentals/.test(none), "not the owner: Markets says no companies are stored", none);
await page.screenshot({ path: path.join(OUT, "5-markets-not-owner.png") });
await page.keyboard.press("Escape");
await page.getByRole("button", { name: "Screeners" }).first().click();
await page.waitForTimeout(2500);
await page.locator(".scr-pill--market .scr-pill-main").first().click();
await page.waitForTimeout(500);
await page.getByText("India", { exact: true }).last().click();
await page.waitForTimeout(5000);
const link = page.locator(".is-company-link").first();
if (await link.count()) {
  await link.click();
  await page.locator("[data-name=company-failure-no_data]").first().waitFor().catch(() => {});
  const t = await page.locator("[data-name=company-failure-no_data]").first().innerText().catch(() => "");
  check(/No fundamentals stored/.test(t), "not the owner: the company page shows the not-available state", t);
  await page.screenshot({ path: path.join(OUT, "6-company-not-owner.png") });
} else check(false, "not the owner: an India screener name to open");
await browser.close();

const failed = results.filter((r) => !r).length;
console.log(`check-company: ${results.length - failed} passed, ${failed} failed (screenshots in ${OUT})`);
process.exit(failed ? 1 : 0);
