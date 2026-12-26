#!/usr/bin/env node
/*
 * The desktop app's saved state for the GUI test, written as its store file (src/data/kv.ts: opentrader.json in the
 * app's config folder) under the test's own home: the first-run tips seen, the hub address set, the guide's NSE
 * watchlists (scripts/guide-shots/state.mjs) with AAPL added, India time.
 *
 *   DESKTOP_E2E_HOME=<home> DESKTOP_E2E_HUB=<portal> node seed-store.mjs
 */
import fs from "node:fs";
import path from "node:path";
import { WATCHLISTS } from "../guide-shots/state.mjs";

const HOME = process.env.DESKTOP_E2E_HOME;
const HUB = process.env.DESKTOP_E2E_HUB ?? "http://127.0.0.1:25088";
if (!HOME) throw new Error("DESKTOP_E2E_HOME is not set");
const dir = path.join(HOME, "Library/Application Support/com.opentrader.e2e");
fs.mkdirSync(dir, { recursive: true });
const lists = structuredClone(WATCHLISTS);
lists.lists[0].groups.push({ name: "US", rows: [{ ticker: "NASDAQ:AAPL", short: "AAPL", last: "—", changePercent: "", prePostChange: "" }] });
const s = (v) => (typeof v === "string" ? v : JSON.stringify(v));
const store = {
  "ot:_migrated:v1": "1",
  "ot:app-onboarding": "shown",
  "ot:app-settings": s({ crosshairSync: true, downloadFolder: "", downloadAsk: false, hubAddress: HUB, wheelScrollSpeed: 1, wheelZoomSpeed: 1, _v: 2 }),
  "ot:timezone": s({ label: "Exchange", iana: "Asia/Kolkata" }),
  "ot:watchlist:lists:v1": s(lists),
  "ot:sync:enabled": "0",
};
fs.writeFileSync(path.join(dir, "opentrader.json"), JSON.stringify(store, null, 2));
console.log(`desktop-e2e: store seeded in ${dir}`);
