#!/usr/bin/env node
/*
 * The user guide's desktop-only screenshots (market-data-hub webapp/site/src/assets/guide/screenshots.json), taken in
 * the desktop app run by run.sh (its driver; window 1456 x 900 at scale 2): the Scalping Desk, Settings > Market data
 * hub signed in, and the Import CSV dialog's trading hours. Writes WebP into $GUIDE_DEST (cwebp: a whole window at
 * 1456 px wide, a part at its 2x pixels, as scripts/guide-shots/run.sh does).
 *
 *   GUIDE_DEST=<site>/src/assets/guide node guide-shots.mjs [desk-overview settings-hub your-data-hours]
 *
 * Needs the US listings (the app started with a gateway token) for the desk, and the stack's NSE bars (seed.mjs) for
 * the CSV files.
 */
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { driver, PAGE_HELPERS, STEP_HELPERS } from "./driver.mjs";
import { admin, consent, newUser } from "./hub.mjs";
import { localSeries } from "../guide-shots/files.mjs";

const WORK = process.env.DESKTOP_E2E_WORK ?? fs.mkdtempSync("/tmp/ot-desktop-shots-");
const DEST = process.env.GUIDE_DEST;
if (!DEST) throw new Error("GUIDE_DEST is not set");
const RAW = path.join(WORK, "guide-raw");
fs.mkdirSync(RAW, { recursive: true });
const only = process.argv.slice(2);
const d = driver();
const ev = (b) => d.ev(b);
const sleep = d.sleep;
const install = async () => {
  await ev(PAGE_HELPERS);
  await ev(STEP_HELPERS);
};

/** The page's PNG at 2x, written as WebP: the window at 1456 px wide, or the CSS box `clip` at its 2x pixels. */
async function save(name, clip) {
  const png = await d.snap(path.join(RAW, `${name}.png`));
  const out = path.join(DEST, `${name}.webp`);
  const args = clip
    ? ["-q", "86", "-crop", ...[clip.x, clip.y, clip.width, clip.height].map((v) => String(Math.round(v * 2))), png, "-o", out]
    : ["-q", "82", "-resize", "1456", "0", png, "-o", out];
  execFileSync("cwebp", args, { stdio: "ignore" });
  console.log(`  ok   ${name}`);
}

if (!(await d.ready())) throw new Error("the app does not answer its driver");
await d.size(1456, 900);
await install();
await d.until(`return !!document.querySelector("canvas")`, 60000);

const want = (n) => only.length === 0 || only.includes(n);

if (want("settings-hub")) {
  // Signed in as the guide's Trader; the address shown as a hub's public one (the field is not saved).
  const before = (await d.opened()).length;
  await ev(`await __e2e.settings("Market data hub"); document.querySelector("[data-name=hub-sign-in]")?.click(); return true`);
  let url = null;
  for (let i = 0; i < 40 && !url; i++) {
    await sleep(250);
    url = (await d.opened()).slice(before).find((u) => u.includes("/oauth/authorize"));
  }
  if (!url) throw new Error("no sign-in URL");
  const u = await newUser(await admin(), "trader", ["sync:rw", "community:rw", "stream:rt"], {
    name: "Trader",
    email: `trader.${Date.now().toString(36)}@example.com`,
  });
  await consent(u.portal, url);
  await d.until(`return /Signed in as/.test(document.querySelector(".app-settings-hub")?.innerText ?? "")`, 20000);
  await ev(`const i = document.querySelector(".app-settings-hub input");
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, "https://hub.example.com");
    document.activeElement?.blur();
    // The test's home has no keychain: the note that the session ends with the app is the test's, not a user's.
    for (const e of document.querySelectorAll(".app-settings-hub *")) if (e.children.length === 0 && /Signed in until the app closes/.test(e.textContent)) e.style.display = "none";
    return true`);
  await sleep(600);
  await save("settings-hub", await ev(`return __e2e.box(document.querySelector(".app-settings-dialog"))`));
  await ev(`__e2e.closeSettings(); return true`);
}

if (want("your-data-hours")) {
  // The Import CSV dialog of the Local tab, with the NIFTY files of seed.mjs's bars (the file picker answered by the
  // page: the dialog's file input gets them as a user's pick would).
  const files = (await localSeries(RAW)).map((f) => ({ name: path.basename(f), text: fs.readFileSync(f, "utf8") }));
  await ev(`window.__e2eFiles = ${JSON.stringify(files)};
    const orig = HTMLInputElement.prototype.click;
    HTMLInputElement.prototype.click = function () {
      if (this.type !== "file") return orig.call(this);
      HTMLInputElement.prototype.click = orig;
      const dt = new DataTransfer();
      for (const f of window.__e2eFiles) dt.items.add(new File([f.text], f.name, { type: "text/csv" }));
      this.files = dt.files;
      this.dispatchEvent(new Event("change"));
    };
    return true`);
  await ev(`__e2e.click(__e2e.byLabel("Symbol search")); return true`);
  await sleep(700);
  await ev(`__e2e.click(__e2e.byText("Local", "[role=dialog] *")); return true`);
  await sleep(600);
  await ev(`__e2e.click([...document.querySelectorAll("[role=dialog] *")].filter((e) => e.children.length === 0 && /Import CSV/.test(e.textContent)).pop()); return true`);
  await d.until(`return !!document.querySelector("[data-name=import-series-dialog]")`, 15000);
  await ev(`const dlg = document.querySelector("[data-name=import-series-dialog]");
    const zone = dlg.querySelector("select");
    if (zone && [...zone.options].some((o) => o.text === "Asia/Kolkata")) { zone.value = [...zone.options].find((o) => o.text === "Asia/Kolkata").value; zone.dispatchEvent(new Event("change", { bubbles: true })); }
    __e2e.click([...dlg.querySelectorAll("*")].filter((e) => e.children.length === 0 && /From the bars/.test(e.textContent)).pop());
    return true`);
  await sleep(500);
  await ev(`__e2e.click(__e2e.byText("Custom")); return true`);
  await sleep(500);
  await ev(`const t = document.querySelectorAll("[data-name=import-series-dialog] input[type=time]");
    if (t.length >= 2) { __e2e.fill(t[0], "09:15"); __e2e.fill(t[1], "15:30"); }
    document.activeElement?.blur(); return t.length`);
  await sleep(800);
  await save("your-data-hours", await ev(`return __e2e.box(document.querySelector("[data-name=import-series-dialog]"))`));
  await ev(`__e2e.key("Escape"); return true`);
  await sleep(300);
  await ev(`__e2e.key("Escape"); return true`);
}

if (want("desk-overview")) {
  await ev(`__e2e.click(__e2e.byLabel("New tab")); return true`);
  await sleep(700);
  await ev(`__e2e.click(__e2e.all("[role=menuitem]").find((e) => /Scalping Desk/.test(e.innerText))); return true`);
  await d.until(`return !!__e2e.byText("Tile windows", "button, button *")`, 15000);
  await sleep(3000);
  await ev(`__e2e.click(__e2e.byText("Tile windows", "button, button *")); return true`);
  await sleep(4000);
  await ev(`document.activeElement?.blur(); return true`);
  await save("desk-overview");
}
