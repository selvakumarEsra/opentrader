#!/usr/bin/env node
/*
 * Public ideas in a real headless Chrome (specs/hub-community.md REQ-COMC-020), on the guide environment of env.mjs
 * (a web build with VITE_COMMUNITY_ENABLED=1 in GUIDE_STATIC_DIR) against the hub's e2e stack, whose community
 * website folder holds this repo's `vite build --mode community` (dist-community):
 *
 * - the browser version's Community panel posts an idea on NASDAQ:AAPL with the price stated in "Price now", which the
 *   hub answers `price_source: "client"` and the post shows "price stated by the author, not tracked"; then one on
 *   NSE:RELIANCE, priced by the hub, with no such note and no "Price now" field;
 * - the community website does the same for a member signed in with the portal's cookie.
 *
 * Screenshots go to $GUIDE_WORK/check-ideas/.
 *
 *   GUIDE_WORK=<the env's folder> node check-ideas.mjs
 */
import fs from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { openApp } from "./browser.mjs";

const require = createRequire(import.meta.url);
const WORK = process.env.GUIDE_WORK;
const PORTAL = process.env.GUIDE_PORTAL ?? "http://127.0.0.1:25088";
const ADMIN_EMAIL = process.env.GUIDE_ADMIN_EMAIL ?? "admin@e2e.test";
const ADMIN_PASSWORD = "admin-password-e2e-22"; // env.mjs set it
const OUT = path.join(WORK, "check-ideas");
fs.mkdirSync(OUT, { recursive: true });
const results = [];
const check = (ok, what, detail = "") => {
  results.push(ok);
  console.log(`  ${ok ? "ok  " : "FAIL"} ${what}${ok ? "" : `  ${String(detail).slice(0, 400)}`}`);
};
const run = Math.random().toString(36).slice(2, 7);
const expires = new Date(Date.now() + 30 * 86_400_000).toISOString().slice(0, 10);

// ── the browser version ──
{
  const { browser, page, origin } = await openApp({ work: WORK, profile: "profile-ideas" });
  page.setDefaultTimeout(20000);
  const api = (method, p, body) =>
    page.evaluate(async ([m, u, b]) => {
      const r = await fetch(u, { method: m, credentials: "include", headers: b ? { "content-type": "application/json" } : {}, body: b ? JSON.stringify(b) : undefined });
      return { status: r.status, data: await r.json().catch(() => null) };
    }, [method, p, body]);
  await page.goto(`${origin}/`, { waitUntil: "domcontentloaded" });
  await page.waitForTimeout(5000);
  // RELIANCE's price now as the hub reads it, for levels within its 60% rule
  const snap = await api("GET", "/hub/market/v1/snapshot/NSE:RELIANCE");
  const px = [snap.data?.lastTrade?.p, snap.data?.day?.c, snap.data?.prev?.c].find((v) => v > 0) ?? 100;
  // AAPL in the composer's tickers: a followed community
  for (const t of ["NASDAQ:AAPL", "NSE:RELIANCE"]) {
    const f = await api("POST", `/api/community/communities/t:${t}/follow`);
    check(f.status === 200 || f.status === 201 || f.status === 204, `the member follows ${t} (the composer's tickers)`, JSON.stringify(f));
  }
  await page.reload({ waitUntil: "domcontentloaded" }); // the session's member, with these follows
  await page.waitForTimeout(5000);
  // a first start's dialog (welcome, what's new) closes with Escape
  for (let i = 0; i < 3 && (await page.locator(".ot-dlg-layer").count()); i++) {
    await page.keyboard.press("Escape");
    await page.waitForTimeout(400);
  }
  await page.screenshot({ path: path.join(OUT, "app-start.png") });
  await page.locator("[aria-label=Community]").first().click();
  await page.waitForTimeout(2000);

  const post = async (ticker, levels, price) => {
    await page.locator("[aria-label='New post']").first().click();
    await page.waitForTimeout(800);
    const pub = page.getByRole("radio", { name: "Public" }).or(page.locator("button", { hasText: /^Public$/ })).first();
    if (await pub.count()) await pub.click();
    await page.locator(".cm-select").first().click();
    await page.waitForTimeout(300);
    await page.getByText(ticker, { exact: true }).last().click();
    await page.waitForTimeout(500);
    const priceField = page.locator("input[aria-label='Price now']");
    const shown = await priceField.count();
    if (price != null && shown) {
      await page.waitForTimeout(1500); // the last daily close, when the app has the listing's bars
      await priceField.fill(String(price));
    }
    await page.locator(".cm-composer input.cm-input").first().fill(`${ticker} long ${run}`);
    await page.locator("input[aria-label=Entry]").fill(String(levels.entry));
    await page.locator("input[aria-label=Stop]").fill(String(levels.stop));
    await page.locator("input[aria-label=Target]").fill(String(levels.target));
    await page.screenshot({ path: path.join(OUT, `app-compose-${ticker.replace(":", "-")}.png`) });
    await page.getByRole("button", { name: "Post idea" }).click();
    await page.waitForTimeout(3000);
    await page.screenshot({ path: path.join(OUT, `app-post-${ticker.replace(":", "-")}.png`) });
    return { shown, text: await page.locator("body").innerText() };
  };
  const us = await post("NASDAQ:AAPL", { entry: 205, stop: 195, target: 225 }, 200);
  check(us.shown === 1, "app: a public idea on NASDAQ:AAPL asks for the price now");
  check(us.text.includes("price stated by the author, not tracked"), "app: the posted AAPL idea shows it is priced by its author, not tracked", us.text.slice(0, 600));
  await page.locator("[aria-label=Back]").first().click().catch(() => {});
  await page.waitForTimeout(800);
  const lv = { entry: +(px * 1.02).toFixed(2), stop: +(px * 0.97).toFixed(2), target: +(px * 1.1).toFixed(2) };
  const ind = await post("NSE:RELIANCE", lv, null);
  check(ind.shown === 0, "app: an idea on NSE:RELIANCE has no price field (the hub prices it)");
  check(ind.text.includes(`NSE:RELIANCE long ${run}`) && !ind.text.includes("price stated by the author") && ind.text.includes("levels locked at posting"),
    "app: the posted RELIANCE idea is the hub's, levels locked at posting", ind.text.slice(0, 600));
  await browser.close();
}

// ── the community website ──
{
  const { chromium } = require(process.env.GUIDE_PLAYWRIGHT ?? "playwright");
  const browser = await chromium.launch({ channel: process.env.GUIDE_CHROME_CHANNEL ?? "chrome" });
  // a member made by the stack's admin, with the Community
  const admin = await browser.newContext();
  const xsrf = async (ctx) => (await ctx.cookies(PORTAL)).find((c) => c.name === "XSRF-TOKEN")?.value ?? "";
  const login = async (ctx, email, password) => {
    await ctx.request.get(`${PORTAL}/api/meta`);
    return ctx.request.post(`${PORTAL}/api/auth/login`, { data: { email, password }, headers: { "x-xsrf-token": decodeURIComponent(await xsrf(ctx)) } });
  };
  check((await login(admin, ADMIN_EMAIL, ADMIN_PASSWORD)).ok(), "website: the stack's admin signs in to the portal");
  const email = `ideas-${run}@example.com`, password = `ideas-${run}-pass-1234`;
  const h = { "x-xsrf-token": decodeURIComponent(await xsrf(admin)) };
  const c = await admin.request.post(`${PORTAL}/api/admin/users`, { data: { email, name: `Ideas ${run}`, role: "user", password, must_change: false }, headers: h });
  const listed = await (await admin.request.get(`${PORTAL}/api/admin/users?q=${encodeURIComponent(email)}`)).json().catch(() => ({}));
  const rows = listed.users ?? listed.items ?? (Array.isArray(listed) ? listed : []);
  const id = (await c.json().catch(() => ({})))?.id ?? rows.find((u) => u.email === email)?.id;
  const g = await admin.request.put(`${PORTAL}/api/admin/users/${id}/app-scopes`, { data: { scopes: ["community:rw"] }, headers: h });
  check(!!id && g.ok(), "website: a member with the Community", `${c.status()} ${g.status()}`);

  const ctx = await browser.newContext({ viewport: { width: 1280, height: 1000 }, locale: "en-GB" });
  check((await login(ctx, email, password)).ok(), "website: the member signs in to the portal");
  const page = await ctx.newPage();
  page.setDefaultTimeout(20000);
  const field = (label) => page.locator(".cs-field", { has: page.locator(`label:text-is("${label}")`) }).locator("input").first();
  const post = async (ticker, levels, price) => {
    await page.goto(`${PORTAL}/community/submit?to=${encodeURIComponent(`t:${ticker}`)}&type=idea`, { waitUntil: "domcontentloaded" });
    await page.waitForTimeout(2500);
    await field("Ticker").fill(ticker);
    await field("Title — state the setup, not the hype").fill(`${ticker} long ${run} (site)`);
    await field("Entry").fill(String(levels.entry));
    await field("Stop").fill(String(levels.stop));
    await field("Target").fill(String(levels.target));
    await field("Expires").fill(expires);
    const priceField = page.locator("input[name=price-now]");
    const shown = await priceField.count();
    if (price != null && shown) await priceField.fill(String(price));
    await page.screenshot({ path: path.join(OUT, `site-compose-${ticker.replace(":", "-")}.png`), fullPage: true });
    await page.getByRole("button", { name: "Post idea" }).click();
    await page.waitForURL(/\/community\/.*\/comments\//, { timeout: 15000 }).catch(() => {});
    await page.waitForTimeout(2500);
    await page.screenshot({ path: path.join(OUT, `site-post-${ticker.replace(":", "-")}.png`), fullPage: true });
    return { shown, url: page.url(), text: await page.locator("body").innerText() };
  };
  const us = await post("NASDAQ:AAPL", { entry: 205, stop: 195, target: 225 }, 200);
  check(us.shown === 1, "website: an idea on NASDAQ:AAPL asks for the price now");
  check(/\/community\/.*\/comments\//.test(us.url) && us.text.includes("Price stated by the author, not tracked."), "website: the posted AAPL idea shows it is priced by its author, not tracked", `${us.url} ${us.text.slice(0, 600)}`);
  const r = await ctx.request.get(`${PORTAL}/community/tickers/${encodeURIComponent("NSE:RELIANCE")}/bars`);
  const bars = (await r.json().catch(() => ({})))?.bars ?? [];
  const px = bars.at(-1)?.close ?? 100;
  const ind = await post("NSE:RELIANCE", { entry: +(px * 1.02).toFixed(2), stop: +(px * 0.97).toFixed(2), target: +(px * 1.1).toFixed(2) }, null);
  check(ind.shown === 0, "website: an idea on NSE:RELIANCE has no price field (the hub prices it)");
  check(/\/community\/.*\/comments\//.test(ind.url) && !ind.text.includes("Price stated by the author") && ind.text.includes("Levels locked at posting. Resolves on stop, target"),
    "website: the posted RELIANCE idea is the hub's", `${ind.url} ${ind.text.slice(0, 600)}`);
  await browser.close();
}

const failed = results.filter((ok) => !ok).length;
console.log(`check-ideas: ${results.length - failed} passed, ${failed} failed (screenshots in ${OUT})`);
process.exit(failed ? 1 : 0);
