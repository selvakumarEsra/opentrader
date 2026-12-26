/*
 * One recipe per screenshot of the guide: `file` (the name in screenshots.json, without extension) and `run(ctx)`,
 * which brings the app to the screen and answers the part to keep ("window", or a clip in CSS pixels).
 */
import fs from "node:fs";
import path from "node:path";
import { journalCsv, localSeries } from "./files.mjs";

const MENU = "[role=menu]";
const DIALOG = "[role=dialog]";
/** the empty end of the bottom bar: a place for the mouse where no tooltip opens */
const park = (page) => page.mouse.move(600, 880);

async function accountMenu({ btn, sleep, page }) {
  await btn("Account menu").click();
  await park(page);
  await sleep(400);
}
async function appSettings(c) {
  await accountMenu(c);
  await c.page.getByText("App settings").click();
  await c.sleep(800);
}
/** every open menu, framed together */
async function menus({ page, box, union }, pad = 4) {
  const m = page.locator(MENU);
  const bs = [];
  for (let i = 0; i < (await m.count()); i++) if (await m.nth(i).isVisible()) bs.push(await box(m.nth(i), pad));
  return union(...bs);
}
async function indicatorsDialog({ btn, sleep, page }) {
  await btn("Indicators, metrics, and strategies").click();
  await park(page);
  await sleep(800);
}
async function addIndicator(c, query, name, tab) {
  await indicatorsDialog(c);
  if (tab) {
    await c.page.locator(".indicators-dialog").getByText(tab, { exact: true }).click();
    await c.sleep(400);
  }
  await c.page.keyboard.type(query);
  await c.sleep(700);
  await c.page.locator(".indicators-dialog").getByText(name, { exact: true }).first().click();
  await c.sleep(1200);
  await c.esc();
}
/** A trendline across RELIANCE's daily chart, selected. */
async function trendline(c) {
  await c.btn("Trendline", true).click();
  await c.page.mouse.click(330, 600);
  await c.sleep(200);
  await c.page.mouse.click(780, 470);
  await c.sleep(500);
  await c.page.mouse.click(555, 535);
  await c.sleep(700);
}
/** The tab's layout `code` ("4": a 2 x 2 grid) with these symbols, one per chart. */
function layoutTab(c, code, panes, sync = {}) {
  const t = c.tabs()[0];
  t.layout = code;
  t.panes = panes.map(([symbol, interval], i) => ({ id: `pane-${i}`, symbol, interval, chartType: "candle", session: "RTH", indicators: ["volume"] }));
  t.sync = { ...t.sync, crosshair: true, time: false, ...sync };
  return [t];
}
const SCRIPTS = {
  "two-averages": [
    "Two averages",
    `indicator("Two averages", { overlay: true });

const fast = ta.sma(close, input.int(20, "Fast length"));
const slow = ta.sma(close, input.int(50, "Slow length"));

plot(fast, "Fast", { color: "#2962FF" });
plot(slow, "Slow", { color: "#FF9800" });

// a green triangle under the bar where the fast average crosses above the slow one
plotshape(ta.crossover(fast, slow), "Cross up", { style: "triangleup", location: "belowbar", color: "#26A69A", size: "small" });
`,
  ],
  "ema-cross": [
    "EMA cross strategy",
    `strategy("EMA cross strategy", { overlay: true });

const fast = ta.ema(close, 9);
const slow = ta.ema(close, 21);
plot(fast, "Fast EMA", { color: "#2962FF" });
plot(slow, "Slow EMA", { color: "#FF9800" });
`,
  ],
};
function scriptState() {
  const now = Date.parse("2026-12-22T11:30:00+05:30");
  const v = { "ot:oakscript:scripts": Object.entries(SCRIPTS).map(([id, [name]]) => ({ id, name })), "ot:oakscript:currentScript": "two-averages" };
  Object.entries(SCRIPTS).forEach(([id, [name, source]], i) => {
    v[`ot:oakscript:script:${id}`] = { id, name, source, createdAt: now - (i + 3) * 86400e3, updatedAt: now - i * 2 * 86400e3 };
  });
  return v;
}
async function openEditor(c) {
  await c.btn("OakScript Editor").click();
  await park(c.page);
  await c.sleep(2500);
}
async function startReplay(c, x = 560) {
  await c.btn("Bar replay").click();
  await c.sleep(800);
  await c.page.mouse.move(x, 300);
  await c.sleep(600);
}
async function openScreener(c) {
  await c.btn("Screeners").click();
  await park(c.page);
  await c.sleep(2000);
}

async function importJournal(c) {
  const f = await journalCsv(c.work);
  await c.btn("Trade journal").click();
  await c.sleep(900);
  const chooser = c.page.waitForEvent("filechooser");
  await c.page.getByText("Import trades", { exact: false }).last().click();
  await (await chooser).setFiles(f);
  await c.sleep(1200);
  await c.page.locator(DIALOG).getByRole("button", { name: "Import" }).click();
  await c.sleep(3000);
}
async function importLocal(c) {
  const files = await localSeries(c.work);
  await c.btn("Symbol search").click();
  await c.sleep(500);
  await c.page.locator(DIALOG).getByText("Local", { exact: true }).click();
  await c.sleep(500);
  const chooser = c.page.waitForEvent("filechooser");
  await c.page.getByText("Import CSV", { exact: false }).last().click();
  await (await chooser).setFiles(files);
  await c.sleep(1200);
  // the files' times are India time
  const zone = c.page.locator(DIALOG).last().locator("select").first();
  if (await zone.count()) await zone.selectOption({ label: "Asia/Kolkata" }).catch(() => {});
}
async function replayTrade(c, interval = "1") {
  await c.fresh({ "ot:tabs:main": c.tabs("NSE:RELIANCE", interval) });
  await c.btn("Bar replay").click();
  await c.sleep(800);
  await c.page.mouse.click(520, 300);
  await c.sleep(1500);
  await c.btn("Trade", true).click();
  await park(c.page);
  await c.sleep(1200);
}

export const RECIPES = [
  // ── getting started ──
  {
    file: "overview",
    async run({ fresh, sleep }) {
      await fresh();
      await sleep(1500);
      return "window";
    },
  },
  // ── charts ──
  {
    file: "charts-symbol-search",
    async run({ fresh, btn, sleep, box, page }) {
      await fresh({ "ot:recent-symbols:search": ["NSE:RELIANCE", "NSE:HDFCBANK", "NSE:TCS", "NSE:INFY", "NSE:ICICIBANK", "NSE:SBIN", "NSE:NIFTY 50"] });
      await btn("Symbol search").click();
      await park(page);
      await sleep(500);
      await page.keyboard.press("Backspace");
      await sleep(1200);
      return box(DIALOG);
    },
  },
  {
    file: "charts-intervals",
    async run({ fresh, btn, sleep, box, page }) {
      await fresh();
      await btn("Chart interval").click();
      await park(page);
      await sleep(600);
      const b = await box(MENU);
      return { ...b, height: Math.min(b.height, 420) };
    },
  },
  {
    file: "charts-price-scale",
    async run({ fresh, page, sleep, box }) {
      await fresh();
      await page.mouse.click(1030, 300, { button: "right" });
      await sleep(500);
      return box(MENU);
    },
  },
  // ── drawings ──
  {
    file: "drawings-toolbar",
    async run({ fresh, btn, sleep, box, union, page }) {
      await fresh();
      await btn("Trend tools").click();
      await page.mouse.move(300, 880);
      await sleep(500);
      const t = await box("aside.drawing-toolbar");
      const m = await box(MENU, 4);
      return union({ ...t, height: m.y + m.height - t.y }, m);
    },
  },
  {
    file: "drawings-selected",
    async run(c) {
      await c.fresh();
      await trendline(c);
      await c.page.mouse.move(555, 535);
      await c.sleep(400);
      return { x: 300, y: 380, width: 620, height: 270 };
    },
  },
  {
    file: "drawings-settings",
    async run(c) {
      await c.fresh();
      await trendline(c);
      await c.page.mouse.dblclick(555, 535);
      await c.sleep(900);
      await park(c.page);
      return c.box(DIALOG);
    },
  },
  // ── indicators ──
  {
    file: "indicators-dialog",
    async run(c) {
      await c.fresh();
      await indicatorsDialog(c);
      return c.box(".indicators-dialog");
    },
  },
  {
    file: "indicators-legend",
    async run(c) {
      await c.fresh();
      await addIndicator(c, "Bollinger", "Bollinger Bands");
      await c.page.getByText("BB 20 SMA close 2").first().hover();
      await c.sleep(600);
      return { x: 58, y: 84, width: 520, height: 78 };
    },
  },
  {
    file: "indicators-more",
    async run(c) {
      await c.fresh();
      await addIndicator(c, "Bollinger", "Bollinger Bands");
      const row = c.page.getByText("BB 20 SMA close 2").first();
      await row.hover();
      await c.sleep(400);
      await c.page.locator("button[aria-label=More]").last().click();
      await c.sleep(500);
      await c.page.locator(MENU).getByText("Move to", { exact: false }).first().hover();
      await c.sleep(700);
      return menus(c);
    },
  },
  // ── scripts ──
  {
    file: "scripts-editor",
    async run(c) {
      await c.fresh(scriptState());
      await openEditor(c);
      await c.page.getByText("Add to chart", { exact: true }).click();
      await c.sleep(2500);
      await park(c.page);
      return "window";
    },
  },
  {
    file: "scripts-menu",
    async run(c) {
      await c.fresh(scriptState());
      await openEditor(c);
      await c.page.getByText("Two averages", { exact: true }).first().click();
      await c.sleep(600);
      return menus(c);
    },
  },
  {
    file: "scripts-open",
    async run(c) {
      await c.fresh(scriptState());
      await openEditor(c);
      await c.page.getByText("Two averages", { exact: true }).first().click();
      await c.sleep(500);
      await c.page.locator(MENU).getByText("Open script", { exact: false }).first().click();
      await c.sleep(900);
      return c.box(DIALOG);
    },
  },
  // ── strategy tester ──
  {
    file: "strategy-tester-add",
    async run(c) {
      await c.fresh();
      await indicatorsDialog(c);
      await c.page.locator(".indicators-dialog").getByText("Strategies", { exact: true }).click();
      await c.sleep(700);
      return c.box(".indicators-dialog");
    },
  },
  {
    file: "strategy-tester-chart",
    async run(c) {
      await c.fresh();
      await addIndicator(c, "Supertrend", "Supertrend strategy", "Strategies");
      await c.sleep(2500);
      await park(c.page);
      return "window";
    },
  },
  {
    file: "strategy-tester-report",
    async run(c) {
      await c.fresh();
      await addIndicator(c, "Supertrend", "Supertrend strategy", "Strategies");
      await c.sleep(2500);
      await park(c.page);
      const k = await c.box(c.page.getByText("Key stats", { exact: true }).first());
      return { x: 52, y: k.y - 112, width: 1026, height: 206 };
    },
  },
  // ── bar replay ──
  {
    file: "bar-replay-select",
    async run(c) {
      await c.fresh();
      await startReplay(c, 600);
      return { x: 56, y: 80, width: 1022, height: 465 };
    },
  },
  {
    file: "bar-replay-start-menu",
    async run(c) {
      await c.fresh();
      await startReplay(c);
      await c.btn("Select starting point").click();
      await park(c.page);
      await c.sleep(500);
      return menus(c);
    },
  },
  {
    file: "bar-replay-interval-menu",
    async run(c) {
      await c.fresh();
      await startReplay(c);
      await c.page.mouse.click(600, 300);
      await c.sleep(1200);
      await c.btn("Update interval").click();
      await park(c.page);
      await c.sleep(500);
      return menus(c);
    },
  },
  // ── screener ──
  {
    file: "screener-panel",
    async run(c) {
      await c.fresh();
      await openScreener(c);
      await c.sleep(3000);
      return c.box(".screener-panel, [aria-label='Stock Screener']");
    },
  },
  {
    file: "screener-filter",
    async run(c) {
      await c.fresh();
      await openScreener(c);
      await c.page.locator("button", { hasText: "Mkt cap" }).first().click();
      await park(c.page);
      await c.sleep(500);
      return c.box(".scr-popover", 4);
    },
  },
  {
    file: "screener-add-filter",
    async run(c) {
      await c.fresh();
      await openScreener(c);
      await c.btn("Add new filter").click();
      await park(c.page);
      await c.sleep(500);
      return c.box(".scr-popover", 4);
    },
  },
  // ── watchlists ──
  {
    file: "watchlists-panel",
    async run({ fresh, sleep, box, union }) {
      await fresh();
      await sleep(1500);
      return union(await box("aside.watchlist"), await box("aside.watchlist-detail"));
    },
  },
  {
    file: "watchlists-list-menu",
    async run({ fresh, sleep, box, page }) {
      await fresh();
      await page.locator("button.watchlist-name").click();
      await park(page);
      await sleep(500);
      return box(MENU, 4);
    },
  },
  {
    file: "watchlists-open-list",
    async run({ fresh, sleep, box, page }) {
      await fresh();
      await page.locator("button.watchlist-name").click();
      await sleep(400);
      await page.locator(MENU).getByText("Open list", { exact: false }).last().click();
      await park(page);
      await sleep(800);
      return box(page.locator(DIALOG).last());
    },
  },
  // ── alerts ──
  {
    file: "alerts-create",
    async run(c) {
      await c.fresh();
      await c.btn("Create alert").click();
      await park(c.page);
      await c.sleep(900);
      return c.box("[role=dialog].ad");
    },
  },
  {
    file: "alerts-conditions",
    async run(c) {
      await c.fresh();
      await c.btn("Create alert").click();
      await c.sleep(800);
      await c.page.locator(DIALOG).getByText("Crossing", { exact: true }).first().click();
      await park(c.page);
      await c.sleep(500);
      return c.union(await c.box("[role=dialog].ad"), await c.box(".ad-menu-list", 4));
    },
  },
  {
    file: "alerts-overview",
    async run(c) {
      await c.fresh();
      for (const v of ["1300", "1180"]) {
        await c.btn("Create alert").click();
        await c.sleep(800);
        const value = c.page.locator(DIALOG).locator("input[type=number], input[inputmode=decimal]").first();
        await value.fill(v);
        await c.page.locator(DIALOG).getByRole("button", { name: "Create" }).click();
        await c.sleep(800);
      }
      await c.btn("Alerts").click();
      await park(c.page);
      await c.sleep(1200);
      return "window";
    },
  },
  // ── layouts ──
  {
    file: "layouts-setup",
    async run({ fresh, btn, sleep, box, page }) {
      await fresh();
      await btn("Layout setup").click();
      await park(page);
      await sleep(500);
      return box(MENU, 4);
    },
  },
  {
    file: "layouts-grid",
    async run(c) {
      await c.fresh({ "ot:tabs:main": layoutTab(c, "4", [["NSE:RELIANCE", "1D"], ["NSE:HDFCBANK", "1D"], ["NSE:NIFTY 50", "1D"], ["NSE:TCS", "1D"]]) });
      await c.sleep(2000);
      await c.page.mouse.move(420, 260);
      await c.sleep(800);
      return "window";
    },
  },
  {
    file: "layouts-tab-menu",
    async run({ fresh, page, sleep, box }) {
      await fresh();
      await page.locator(".tab-close-btn").first().locator("xpath=..").click({ button: "right" });
      await park(page);
      await sleep(500);
      return box(MENU, 4);
    },
  },
  // ── journal ──
  {
    file: "journal-import",
    async run(c) {
      await c.fresh();
      const f = await journalCsv(c.work);
      await c.btn("Trade journal").click();
      await c.sleep(900);
      const chooser = c.page.waitForEvent("filechooser");
      await c.page.getByText("Import trades", { exact: false }).last().click();
      await (await chooser).setFiles(f);
      await park(c.page);
      await c.sleep(1500);
      return c.box(DIALOG);
    },
  },
  {
    file: "journal-list",
    async run(c) {
      await c.fresh();
      const f = await journalCsv(c.work);
      await c.btn("Trade journal").click();
      await c.sleep(900);
      const chooser = c.page.waitForEvent("filechooser");
      await c.page.getByText("Import trades", { exact: false }).last().click();
      await (await chooser).setFiles(f);
      await c.sleep(1200);
      await c.page.locator(DIALOG).getByRole("button", { name: "Import" }).click();
      await c.sleep(3000);
      await c.page.locator("button", { hasText: "No grouping" }).first().click();
      await c.sleep(400);
      await c.page.locator(MENU + ", [role=listbox]").getByText("Symbol", { exact: true }).first().click();
      await c.sleep(2500);
      await park(c.page);
      const top = (await c.box(c.page.getByText("Trade journal", { exact: true }).first())).y - 8;
      return { x: 52, y: top, width: 1026, height: 900 - top };
    },
  },
  // ── your data ──
  {
    file: "your-data-import",
    async run(c) {
      await c.fresh();
      const files = await localSeries(c.work);
      await c.btn("Symbol search").click();
      await c.sleep(500);
      await c.page.locator(DIALOG).getByText("Local", { exact: true }).click();
      await c.sleep(500);
      const chooser = c.page.waitForEvent("filechooser");
      await c.page.getByText("Import CSV", { exact: false }).last().click();
      await (await chooser).setFiles(files);
      await park(c.page);
      await c.sleep(1500);
      return c.box(c.page.locator(DIALOG).last());
    },
  },
  {
    file: "journal-chart",
    async run(c) {
      await c.fresh();
      await importJournal(c);
      await c.page.getByText("27/10/2026 09:15", { exact: false }).first().click();
      await c.sleep(6000);
      await park(c.page);
      const bottom = (await c.box(c.page.getByText("Trade journal", { exact: true }).first())).y - 44;
      return { x: 52, y: 80, width: 1026, height: bottom - 80 };
    },
  },
  {
    file: "your-data-chart",
    async run(c) {
      await c.fresh();
      await importLocal(c);
      await c.page.locator(DIALOG).last().getByRole("button", { name: "Import" }).click();
      await c.sleep(1500);
      await c.page.locator(DIALOG).locator("input").first().fill("");
      await c.sleep(800);
      await c.page.locator(DIALOG).getByText("NIFTY", { exact: true }).first().click();
      await c.sleep(2500);
      await c.btn("5", true).click().catch(() => {});
      await c.sleep(2500);
      await c.btn("Chart interval").click();
      await park(c.page);
      await c.sleep(600);
      return { x: 0, y: 0, width: 1080, height: 864 };
    },
  },
  {
    file: "your-data-hours",
    async run(c) {
      await c.fresh();
      await importLocal(c);
      await c.page.locator(DIALOG).last().getByText("From the bars", { exact: false }).first().click();
      await c.sleep(400);
      await c.page.getByText("Custom", { exact: true }).last().click();
      await c.sleep(400);
      const times = c.page.locator(DIALOG).last().locator("input[type=time]");
      if ((await times.count()) >= 2) {
        await times.nth(0).fill("09:15");
        await times.nth(1).fill("15:30");
      }
      await park(c.page);
      await c.sleep(800);
      const d = await c.box(c.page.locator(DIALOG).last());
      const m = c.page.locator(MENU);
      return (await m.count()) ? c.union(d, await menus(c, 0)) : d;
    },
  },
  {
    file: "trading-ticket",
    async run(c) {
      await replayTrade(c);
      const t = c.page.locator("aside.trd-ticket");
      await t.getByText("Limit", { exact: true }).click();
      await c.sleep(300);
      await t.locator("input").nth(1).fill("10");
      for (const sw of await t.locator("[role=switch], input[type=checkbox]").all()) await sw.click().catch(() => {});
      await park(c.page);
      await c.sleep(800);
      return c.box(t);
    },
  },
  {
    file: "trading-ticket-menus",
    async run(c) {
      await replayTrade(c);
      await c.page.locator("aside.trd-ticket").getByText("Shares", { exact: false }).first().click();
      await park(c.page);
      await c.sleep(500);
      return menus(c);
    },
  },
  {
    file: "trading-chart-lines",
    async run(c) {
      await replayTrade(c);
      const t = c.page.locator("aside.trd-ticket");
      await t.locator("input").first().fill("10");
      for (const sw of await t.locator("[role=switch], input[type=checkbox]").all()) await sw.click().catch(() => {});
      await c.sleep(300);
      await t.getByRole("button", { name: /^Buy/ }).last().click();
      await c.sleep(1500);
      await t.getByText("Limit", { exact: true }).click();
      await c.sleep(300);
      await t.getByRole("button", { name: /^Buy/ }).last().click();
      await c.sleep(1500);
      await c.btn("Trade", true).click();
      await park(c.page);
      await c.sleep(1200);
      return { x: 52, y: 80, width: 1026, height: 380 };
    },
  },
  {
    // the browser version has no Scalping Desk: a layout of RELIANCE on 1 and 5 minutes with the watchlist stands in
    file: "desk-overview",
    async run(c) {
      await c.fresh({ "ot:tabs:main": layoutTab(c, "2h", [["NSE:RELIANCE", "1"], ["NSE:RELIANCE", "5"]]) });
      await c.sleep(2500);
      await park(c.page);
      return "window";
    },
  },
  {
    // the Themes screen reads US listings from the OpenTrader gateway, which this browser version has no token for: the
    // tab bar's + menu with Themes stands in
    file: "themes-overview",
    async run(c) {
      await c.fresh();
      await c.btn("New tab").click();
      await park(c.page);
      await c.sleep(600);
      return c.union({ x: 0, y: 0, width: 520, height: 80 }, await menus(c));
    },
  },
  {
    // as above: the Themes tab as this browser version shows it without the gateway's US listings
    file: "themes-heatmap",
    async run(c) {
      await c.fresh();
      await c.btn("New tab").click();
      await c.sleep(400);
      await c.page.getByText("Themes", { exact: true }).click();
      await park(c.page);
      await c.sleep(4000);
      return { x: 128, y: 70, width: 1200, height: 760 };
    },
  },
  // ── settings ──
  {
    file: "settings-general",
    async run(c) {
      await c.fresh();
      await appSettings(c);
      return c.box(DIALOG);
    },
  },
  {
    file: "settings-language",
    async run(c) {
      await c.fresh();
      await accountMenu(c);
      await c.page.getByText("Language", { exact: true }).hover();
      await c.sleep(600);
      return menus(c);
    },
  },
  {
    // the browser version has no Market data hub tab (its server holds the hub address and token): its Sync tab shows
    // the hub account instead
    file: "settings-hub",
    async run(c) {
      await c.fresh();
      await appSettings(c);
      await c.page.locator(DIALOG).getByText("Sync", { exact: true }).click();
      await c.sleep(1200);
      return c.box(DIALOG);
    },
  },
  {
    file: "shortcuts-panel",
    async run(c) {
      await c.fresh();
      await accountMenu(c);
      await c.page.getByText("Keyboard shortcuts").click();
      await c.sleep(600);
      await c.page.getByText("Watchlist", { exact: true }).last().click();
      await c.sleep(600);
      return c.box(DIALOG);
    },
  },
];
