#!/usr/bin/env node
/*
 * The desktop app's GUI test (run.sh starts the app with its driver): each area drives the real app's windows as a
 * user does (clicks, typing) and checks the page's DOM, the app's answers and the page's snapshots. Snapshots of each
 * step go to $DESKTOP_E2E_WORK/shots/.
 *
 *   node steps.mjs [area …]      (no area: all, in order)
 *
 * Areas: us-chart, sign-in, settings, nse-chart, live, clock, closed-listing, india-screener, community, usage.
 */
import fs from "node:fs";
import path from "node:path";
import { driver, PAGE_HELPERS, STEP_HELPERS } from "./driver.mjs";
import { admin, consent, newUser } from "./hub.mjs";
import { natsPublish, relianceTick } from "./nats.mjs";

const WORK = process.env.DESKTOP_E2E_WORK ?? fs.mkdtempSync("/tmp/ot-desktop-e2e-");
const CH = process.env.E2E_CH ?? "http://127.0.0.1:25123";
const SHOTS = path.join(WORK, "shots");
fs.mkdirSync(SHOTS, { recursive: true });
const d = driver();
const only = process.argv.slice(2);

const results = [];
let area = "setup";
function check(ok, what, detail) {
  results.push({ area, ok: !!ok });
  console.log(`${ok ? "  ok  " : "  FAIL"} [${area}] ${what}${ok || detail === undefined ? "" : ` — ${typeof detail === "string" ? detail : JSON.stringify(detail)}`.slice(0, 500)}`);
  return !!ok;
}
const shot = (name) => d.snap(path.join(SHOTS, `${name}.png`)).catch((e) => console.log(`  (no snapshot ${name}: ${e.message})`));
const ev = (body) => d.ev(body);
const until = (body, ms) => d.until(body, ms);
const sleep = d.sleep;

async function install() {
  await ev(PAGE_HELPERS);
  await ev(STEP_HELPERS);
}

const want = (a) => only.length === 0 || only.includes(a);
const user = { current: null };

async function run(name, f) {
  if (!want(name)) return;
  area = name;
  try {
    await install();
    await f();
  } catch (e) {
    check(false, "the area ran", e.stack ?? String(e));
  }
}

// ── start ──
check(await d.ready(), "the app's main window answers the driver");
await install();
check(await until(`return !!__e2e.row("NSE:RELIANCE") && !!document.querySelector("canvas")`, 60000), "the window shows the chart and the seeded watchlist");

await run("us-chart", async () => {
  // A US symbol's bars come from the OpenTrader gateway (the token given to the app's process).
  await ev(`__e2e.click(__e2e.byText("AAPL", ".watchlist-row *")); return true`).catch(() => null);
  const legend = await until(`const l = __e2e.legend(); return /Apple Inc\\./.test(l) && /NASDAQ/.test(l) && /C\\s?[\\d,]+\\.\\d+/.test(l) && l`, 30000);
  check(legend, "NASDAQ:AAPL's chart shows the gateway's bars", legend);
  const badge = await ev(`return __e2e.badge()`);
  check(badge === "Delayed 15 min", "the US chart's badge is the gateway's delay", badge);
  await shot("us-chart");
});

await run("sign-in", async () => {
  // Settings > Market data hub > Sign in: the app opens the hub's sign-in in the system browser (here: the driver
  // keeps the URL), the user signs in and allows; the browser then opens the app's loopback address.
  const before = (await d.opened()).length;
  await ev(`await __e2e.settings("Market data hub"); document.querySelector("[data-name=hub-sign-in]").click(); return true`);
  let url = null;
  for (let i = 0; i < 40 && !url; i++) {
    await sleep(250);
    url = (await d.opened()).slice(before).find((u) => u.includes("/oauth/authorize"));
  }
  check(url, "Sign in opens the hub's authorize page with the app's loopback redirect", url);
  const a = await admin();
  user.current = await newUser(a, "desk", ["sync:rw", "community:rw", "stream:rt"]);
  const c = await consent(user.current.portal, url);
  check(c.status === 200, "the loopback redirect is answered by the app", c);
  const text = await until(`const t = document.querySelector(".app-settings-hub")?.innerText ?? ""; return /Signed in as/.test(t) && t`, 20000);
  check(text && text.includes(user.current.email), "Settings shows the hub account", text);
  check(text && /Real-time: granted/.test(text) && /Community: granted/.test(text) && /Sync: granted/.test(text), "the granted scopes are listed", text);
  await shot("settings-hub");
});

await run("settings", async () => {
  // Account sync with the hub account (Settings > Sync): turned on, the first sync asks, then it is up to date.
  await ev(`await __e2e.settings("Sync"); return true`);
  const account = await ev(`return document.querySelector("[data-name=sync-account]")?.innerText ?? ""`);
  check(user.current && account.includes(user.current.email), "Settings > Sync names the hub account", account);
  await ev(`const i = [...document.querySelectorAll(".app-settings-dialog input[type=checkbox]")].find((i) => /Sync this computer/.test(i.closest("label, div")?.innerText)); if (!i.checked) __e2e.press(i); return true`);
  const asked = await until(`const b = [...document.querySelectorAll(".ot-dlg button")].find((b) => b.textContent.trim() === "Sync this computer"); if (b) __e2e.press(b); return !!b`, 10000);
  check(asked, "turning sync on asks before the first upload");
  const status = await until(`const t = document.querySelector("[data-name=sync-status]")?.innerText ?? ""; return /Up to date|Last synced/.test(t) && t`, 30000);
  check(status, "Settings > Sync shows the sync status: up to date", await ev(`return document.querySelector("[data-name=sync-status]")?.innerText ?? ""`));
  await shot("settings-sync");
  await ev(`__e2e.closeSettings(); return true`);
});

await run("nse-chart", async () => {
  await ev(`__e2e.click(__e2e.row("NSE:RELIANCE")); return true`);
  const legend = await until(`const l = __e2e.legend(); return /RELIANCE INDUSTRIES/.test(l) && /NSE/.test(l) && /C\\s?[\\d,]+\\.\\d+/.test(l) && l`, 30000);
  check(legend, "NSE:RELIANCE's chart shows the hub's bars", legend);
  const badge = await until(`const b = __e2e.badge(); return /Real-time|Polled \\(not live\\)/.test(b) && b`, 25000);
  check(badge === "Real-time", "the badge shows the hub tier: Real-time with stream:rt", badge);
  await shot("nse-chart");
});

await run("live", async () => {
  // The hub's real-time loader publishes on NATS: the app's stream gets the trade, bar and best bid/ask.
  const price = 900 + Math.round(Math.random() * 50);
  for (let i = 0; i < 6; i++) {
    await natsPublish(relianceTick(price));
    await sleep(700);
  }
  const shown = price.toFixed(2);
  const row = await until(`const r = __e2e.row("NSE:RELIANCE"); return r && r.innerText.replace(/,/g, "").includes("${shown}") && r.innerText.replace(/\\n/g, " ")`, 15000);
  check(row, `the watchlist's Last follows the live trade (${shown})`, await ev(`return __e2e.row("NSE:RELIANCE")?.innerText`));
  const bid = await until(`const n = __e2e.axisPixels("#2962FF"); return n > 50 && n`, 10000);
  const ask = await until(`const n = __e2e.axisPixels("#F7525F"); return n > 50 && n`, 10000);
  check(bid && ask, "the chart's price scale shows the bid and ask lines' labels", { bid, ask });
  await shot("nse-live-bid-ask");
});

await run("clock", async () => {
  // An Indian symbol's market clock reads the hub's X-Server-Time (REQ-INHUB-007), a US one's the gateway's.
  const r = await ev(`return await __e2e.invoke("server_clock")`);
  check(r.india?.source === "hub", "the Indian symbols' clock takes the hub's time", r);
  check(r.source === "gateway", "the other symbols' clock takes the gateway's time", r);
});

await run("closed-listing", async () => {
  await ev(`__e2e.click(__e2e.byLabel("Symbol search")); return true`);
  await sleep(700);
  await ev(`__e2e.fill(document.querySelector("[role=dialog] input"), "XYZ"); return true`);
  const rows = await until(`const r = [...document.querySelectorAll("[role=dialog] [role=option], [role=dialog] li")].map((e) => e.innerText.replace(/\\n/g, " ")); return r.some((t) => /15\\/03\\/2019/.test(t) && /NSE/.test(t)) && r`, 15000);
  check(rows, "the symbol search lists the closed NSE listing with its last day", rows);
  await shot("closed-listing-search");
  await ev(`__e2e.click([...document.querySelectorAll("[role=dialog] [role=option], [role=dialog] li")].find((e) => /15\\/03\\/2019/.test(e.innerText))); return true`);
  const legend = await until(`const l = __e2e.legend(); return /Old XYZ Ltd/.test(l) && /C\\s?[\\d,]+\\.\\d+/.test(l) && l`, 20000);
  check(legend, "the closed listing's chart shows its bars", legend);
  await ev(`__e2e.click(__e2e.row("NSE:RELIANCE")); return true`);
});

await run("india-screener", async () => {
  await ev(`if (!document.querySelector(".scr-pill--market")) __e2e.press(document.querySelector("[data-name=screener-dialog-button]")); return true`);
  check(await until(`return !!document.querySelector(".scr-pill--market .scr-pill-main")`, 15000), "the Stock Screener opens");
  await ev(`__e2e.click(document.querySelector(".scr-pill--market .scr-pill-main")); return true`);
  const offered = await until(`const p = document.querySelector(".scr-market-pop"); return p && /India/.test(p.innerText) && p.innerText.replace(/\\n/g, " | ")`, 15000);
  check(offered, "the market list offers India (signed in, no pasted token)", await ev(`return document.querySelector(".scr-market-pop")?.innerText ?? ""`));
  if (offered) await ev(`__e2e.click(__e2e.byText("India", ".scr-market-pop *")); return true`);
  const n = await until(`const s = new Set(document.body.innerText.match(/\\b(NSE|BSE):[A-Z0-9&_-]+/g) ?? []); return s.size >= 5 && s.size`, 30000);
  check(n, "the India market lists the hub's NSE rows", n);
  const headers = await ev(`return [...document.querySelectorAll("[role=columnheader], th")].map((e) => e.innerText.replace(/\\n/g, " ").trim()).filter(Boolean)`);
  // A non-owner account's state has no fundamentals (REQ-INHUB-012.A3): the India columns are the state's.
  check(["Price", "Chg %", "Vol", "Rel vol", "Mkt cap", "Sector"].every((h) => headers.some((x) => x.startsWith(h))), "its columns: Price, Chg %, Vol, Rel vol, Mkt cap, Sector", headers);
  const filters = await ev(`return [...document.querySelectorAll(".scr-pill")].map((e) => e.innerText.trim())`);
  check(["Segment", "Instrument"].every((f) => filters.some((x) => x.startsWith(f))), "India's own filters: Segment, Instrument", filters);
  const cells = await ev(`const r = [...document.querySelectorAll("tr.scr-tr")].find((e) => /NSE:RELIANCE/.test(e.innerText)); return r ? r.innerText.replace(/\\s+/g, " ") : ""`);
  check(/[\d,]+\.\d+/.test(cells), "RELIANCE's row has values", cells);
  await shot("india-screener");
});

await run("community", async () => {
  // The Community panel (right rail) as the hub account's member: a question on the chart's ticker, posted to the hub.
  await ev(`if (document.querySelector(".scr-pill--market")) __e2e.press(document.querySelector("[data-name=screener-dialog-button]")); return true`);
  await sleep(500);
  await ev(`__e2e.press(document.querySelector("[data-name=community]")); return true`);
  const panel = await until(`const p = document.querySelector(".cm-panel"); return p && /Newest/.test(p.innerText) && p.innerText.split("\\n")[0]`, 20000);
  check(panel, "the Community panel opens signed in (the hub session's member)", await ev(`return document.querySelector(".cm-panel")?.innerText.slice(0, 300) ?? ""`));
  await ev(`__e2e.press([...document.querySelectorAll(".cm-panel button")].find((b) => b.getAttribute("aria-label") === "New post" || b.title === "New post")); return true`);
  await until(`return !!document.querySelector(".cm-panel .cm-textarea")`, 10000);
  const title = `Desktop GUI test ${Date.now().toString(36)}: does ${panel} hold here?`;
  await ev(`const p = document.querySelector(".cm-panel");
    __e2e.press([...p.querySelectorAll("button")].find((b) => b.textContent.trim() === "Question"));
    await __e2e.sleep(500);
    __e2e.fill(p.querySelector("input[type=text], input:not([type])"), ${JSON.stringify(title)});
    return true`);
  await ev(`const p = document.querySelector(".cm-panel");
    __e2e.fill(p.querySelector(".cm-textarea"), "Posted by the desktop GUI test (scripts/desktop-e2e).");
    const cb = p.querySelector("input[type=checkbox]"); if (cb?.checked) cb.click();
    await __e2e.sleep(300);
    __e2e.press([...p.querySelectorAll("button.is-primary")].find((b) => b.textContent.trim() === "Post"));
    return true`);
  const shown = await until(`const t = document.querySelector(".cm-panel")?.innerText ?? ""; return t.includes(${JSON.stringify(title)}) && /Add an update|No replies yet/.test(t)`, 20000);
  check(shown, "the panel shows the posted question", await ev(`return document.querySelector(".cm-panel")?.innerText.slice(0, 400) ?? ""`));
  const a = await admin();
  const feed = await a.req("GET", "/community/feed");
  const post = feed.data?.posts?.find((p) => p.title === title);
  check(post && post.author === user.current?.name && post.type === "question", "the hub holds the post, by the account's member", post ?? feed.text.slice(0, 300));
  await shot("community-post");
});

await run("usage", async () => {
  // Opt-in usage statistics (Settings > Service > Privacy): off by default; on, the app's batch lands in the hub's
  // app_events with app = desktop, without the account's e-mail.
  const count = async (q) => Number((await (await fetch(`${CH}/`, { method: "POST", body: q })).text()).trim());
  const before = await count("SELECT count() FROM app_events.events WHERE app = 'desktop'");
  const box = `[...document.querySelectorAll(".app-settings-dialog input[type=checkbox]")].find((i) => /usage statistics/.test(i.closest("label, div")?.innerText))`;
  const was = await ev(`await __e2e.settings("Service"); return ${box}?.checked`);
  check(was === false, "usage statistics are off until switched on", was);
  await ev(`__e2e.press(${box}); await __e2e.sleep(400); __e2e.closeSettings(); return true`);
  await sleep(500);
  await ev(`__e2e.press(document.querySelector("[data-name=screener-dialog-button]")); return true`);
  await sleep(1500);
  await ev(`__e2e.press(document.querySelector("[data-name=screener-dialog-button]")); return true`);
  // The batch goes 30 s after its first event.
  let after = before;
  for (let i = 0; i < 60 && after <= before; i++) {
    await sleep(1000);
    after = await count("SELECT count() FROM app_events.events WHERE app = 'desktop'");
  }
  check(after > before, "the events land in the hub's ClickHouse app_events with app desktop", { before, after });
  const all = await (await fetch(`${CH}/`, { method: "POST", body: "SELECT * FROM app_events.events WHERE app = 'desktop' FORMAT TSV" })).text();
  check(user.current && !all.includes(user.current.email), "no e-mail in app_events");
});

// ── the end ──
const failed = results.filter((r) => !r.ok).length;
const areas = [...new Set(results.map((r) => r.area))];
for (const a of areas) {
  const rs = results.filter((r) => r.area === a);
  console.log(`  ${a}: ${rs.filter((r) => r.ok).length}/${rs.length}`);
}
console.log(`desktop-e2e: ${results.length - failed} passed, ${failed} failed (snapshots in ${SHOTS})`);
process.exit(failed ? 1 : 0);
