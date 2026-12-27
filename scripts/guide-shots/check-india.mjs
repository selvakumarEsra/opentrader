#!/usr/bin/env node
/*
 * The browser version's Indian listings in a real headless Chrome, on the guide environment of env.mjs (the hub's e2e
 * stack seeded by seed.mjs): the symbol search finds RELIANCE (REQ-WEBB-021), the watchlist shows Last and Chg% of
 * NSE:RELIANCE from the hub (REQ-WEBB-022), and the Stock Screener's India market `hub:IN` lists rows (REQ-WEBB-023).
 * Screenshots of each step go to $GUIDE_WORK/check-india/.
 *
 *   GUIDE_WORK=<the env's folder> node check-india.mjs
 */
import fs from "node:fs";
import path from "node:path";
import { openApp } from "./browser.mjs";
import { BASE } from "./state.mjs";

const WORK = process.env.GUIDE_WORK;
const OUT = path.join(WORK, "check-india");
fs.mkdirSync(OUT, { recursive: true });
const { browser, page, origin } = await openApp({ work: WORK, scale: 1 });
page.setDefaultTimeout(20000);
const results = [];
const check = (ok, what, detail = "") => {
  results.push(ok);
  console.log(`  ${ok ? "ok  " : "FAIL"} ${what}${ok ? "" : `  ${String(detail).slice(0, 300)}`}`);
};
const shot = (name) => page.screenshot({ path: path.join(OUT, `${name}.png`) });

await page.goto(`${origin}/`, { waitUntil: "domcontentloaded" });
await page.evaluate((v) => {
  localStorage.clear();
  for (const [k, x] of Object.entries(v)) localStorage.setItem(k, typeof x === "string" ? x : JSON.stringify(x));
}, BASE);
await page.reload({ waitUntil: "load" });
await page.waitForTimeout(4000);

// The symbol search: RELI lists RELIANCE on NSE.
await page.getByRole("button", { name: "Symbol search" }).first().click();
await page.waitForTimeout(400);
await page.keyboard.type("RELI");
const found = await page
  .locator("[role=dialog]")
  .getByText("RELIANCE", { exact: true })
  .first()
  .waitFor({ timeout: 15000 })
  .then(() => true, () => false);
const dialogText = await page.locator("[role=dialog]").first().innerText().catch(() => "");
check(found && /NSE/.test(dialogText), "symbol search: RELI lists RELIANCE on NSE", dialogText);
await shot("1-search");
await page.keyboard.press("Escape");

// The watchlist (state.mjs: the Growth list holds NSE:RELIANCE): Last and Chg% from the hub's snapshots.
const row = page.locator("[data-ticker='NSE:RELIANCE'], [data-symbol='NSE:RELIANCE']").first();
let rowText = "";
for (let i = 0; i < 30 && !/\d[\d,]*\.\d+.*[+-−]?\d+\.\d+%/s.test(rowText); i++) {
  await page.waitForTimeout(1000);
  rowText = (await row.count()) ? await row.innerText() : await page.locator(".watchlist, [class*=watchlist]").first().innerText().catch(() => "");
}
const line = rowText.split("\n").join(" ");
check(/RELIANCE/.test(rowText) && /\d[\d,]*\.\d+/.test(line) && /%/.test(line), "watchlist: NSE:RELIANCE shows Last and Chg%", line);
// The Details panel of the selected RELIANCE row: the hub's sector (REQ-WEBB-022.A5).
const detail = await page.locator("dt", { hasText: "Sector" }).first().locator("xpath=..").innerText().catch(() => "");
check(/Oil Gas/i.test(detail), "details: NSE:RELIANCE's sector from the hub", detail.split("\n").join(" "));
await shot("2-watchlist");

// The Stock Screener on India (hub:IN): rows from the hub's India state.
await page.getByRole("button", { name: "Screeners" }).first().click();
await page.waitForTimeout(2500);
await page.locator(".scr-pill--market .scr-pill-main").first().click();
await page.waitForTimeout(500);
await page.getByText("India", { exact: true }).last().click();
await page.waitForTimeout(5000);
const pill = await page.locator(".scr-pill--market").first().innerText().catch(() => "");
const body = await page.locator("body").innerText();
const rows = new Set(body.match(/\b(NSE|BSE):[A-Z0-9&_-]+/g) ?? []);
check(/India/.test(pill) && rows.size >= 5, "screener: the India market lists the hub's rows", `${pill} | ${[...rows].slice(0, 8).join(" ")}`);
// The chart's badge on an Indian symbol is the hub tier (REQ-HLS-005), never "Plugin data".
const badge = await page.locator("[data-qa-id=data-delay-badge]").first().innerText().catch(() => "");
check(/Polled \(not live\)|Real-time/.test(badge), "the chart's badge shows the hub tier", badge);
await shot("3-screener-india");

await browser.close();
const failed = results.filter((r) => !r).length;
console.log(`check-india: ${results.length - failed} passed, ${failed} failed (screenshots in ${OUT})`);
process.exit(failed ? 1 : 0);
