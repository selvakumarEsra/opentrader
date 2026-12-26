#!/usr/bin/env node
/*
 * The user guide's screenshots (market-data-hub webapp/site/src/assets/guide/screenshots.json), taken in this repo's
 * browser version against the guide environment of env.mjs. One PNG per entry in $GUIDE_OUT, at twice the CSS size
 * (a whole window is taken at 1456 x 900 CSS pixels). run.sh turns them into WebP.
 *
 *   node shots.mjs [name ...]        env: GUIDE_WORK, GUIDE_OUT, GUIDE_CH (the stack's ClickHouse, for the CSV files)
 */
import fs from "node:fs";
import path from "node:path";
import { openApp } from "./browser.mjs";
import { BASE, WATCHLISTS, tabs } from "./state.mjs";
import { RECIPES } from "./recipes.mjs";

const WORK = process.env.GUIDE_WORK;
const OUT = process.env.GUIDE_OUT ?? path.join(WORK, "shots");
fs.mkdirSync(OUT, { recursive: true });
const only = process.argv.slice(2);

const { browser, page, origin } = await openApp({ work: WORK, scale: 2 });
page.on("pageerror", (e) => process.env.GUIDE_DEBUG && console.log("pageerror:", e.message.slice(0, 200)));
page.setDefaultTimeout(15000);

/** A fresh app: the saved state of state.mjs and `extra` (key -> value; strings as they are). */
async function fresh(extra = {}) {
  if (!page.url().startsWith(origin)) await page.goto(`${origin}/`, { waitUntil: "domcontentloaded" });
  await page.evaluate((v) => {
    localStorage.clear();
    for (const [k, x] of Object.entries(v)) localStorage.setItem(k, typeof x === "string" ? x : JSON.stringify(x));
  }, { ...BASE, ...extra });
  await page.reload({ waitUntil: "load" });
  await page.waitForTimeout(3500);
  await page.mouse.move(5, 895);
}
const sleep = (ms) => page.waitForTimeout(ms);
const esc = async () => {
  await page.keyboard.press("Escape");
  await sleep(250);
};
/** The box of `loc` grown by `pad` CSS pixels, inside the window. */
async function box(loc, pad = 0) {
  const b = await (typeof loc === "string" ? page.locator(loc).first() : loc).boundingBox();
  if (!b) throw new Error(`nothing to frame (${loc})`);
  const x = Math.max(0, b.x - pad);
  const y = Math.max(0, b.y - pad);
  return { x, y, width: Math.min(1456 - x, b.width + 2 * pad), height: Math.min(900 - y, b.height + 2 * pad) };
}
const union = (...bs) => {
  const x = Math.min(...bs.map((b) => b.x));
  const y = Math.min(...bs.map((b) => b.y));
  return { x, y, width: Math.max(...bs.map((b) => b.x + b.width)) - x, height: Math.max(...bs.map((b) => b.y + b.height)) - y };
};
const btn = (name, exact = false) => page.getByRole("button", { name, exact }).first();
const ctx = { page, origin, fresh, sleep, esc, box, union, btn, WATCHLISTS, tabs, work: WORK };

let ok = 0;
const failed = [];
for (const r of RECIPES) {
  if (only.length && !only.includes(r.file)) continue;
  try {
    const clip = await r.run(ctx);
    await sleep(r.settle ?? 400);
    await page.screenshot({ path: path.join(OUT, `${r.file}.png`), ...(clip && clip !== "window" ? { clip } : {}) });
    ok++;
    console.log(`  ok   ${r.file}`);
  } catch (e) {
    failed.push(r.file);
    console.log(`  FAIL ${r.file}: ${e.message.split("\n")[0]}`);
    await page.screenshot({ path: path.join(OUT, `_failed-${r.file}.png`) }).catch(() => {});
  }
  await page.keyboard.press("Escape").catch(() => {});
}
await browser.close();
console.log(`guide-shots: ${ok} taken${failed.length ? `, failed: ${failed.join(" ")}` : ""}`);
process.exit(failed.length ? 1 : 0);
