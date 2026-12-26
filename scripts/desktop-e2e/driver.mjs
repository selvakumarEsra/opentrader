/*
 * The client of the desktop app's test driver (src-tauri/src/e2e_driver.rs, debug builds started with
 * OPENTRADER_E2E_DRIVER=<port>): runs code in a window's page, takes the page's snapshot, sizes the window and reads
 * the URLs the app asked the system browser to open. macOS's web view has no DevTools protocol; this stands in for it.
 */
import fs from "node:fs";

export function driver(port = Number(process.env.DESKTOP_E2E_PORT ?? 9231)) {
  const base = `http://127.0.0.1:${port}`;
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

  /** Runs `body` (an async function's body) in the page of `window`; its JSON value, or throws the page's error. */
  async function ev(body, window = "main") {
    const r = await fetch(`${base}/eval?window=${encodeURIComponent(window)}`, { method: "POST", body });
    const text = await r.text();
    if (r.status !== 200) throw new Error(`eval: ${r.status} ${text}`);
    const v = JSON.parse(text);
    if (v.error) throw new Error(`page: ${v.error}`);
    return v.ok;
  }

  /** Waits until `body` answers a truthy value (checked every 500 ms); the value, or null after `ms`. */
  async function until(body, ms = 20000, window = "main") {
    const end = Date.now() + ms;
    for (;;) {
      const v = await ev(body, window).catch(() => null);
      if (v) return v;
      if (Date.now() > end) return null;
      await sleep(500);
    }
  }

  /** The page of `window` as PNG, written to `file`. */
  async function snap(file, window = "main") {
    const r = await fetch(`${base}/snapshot?window=${encodeURIComponent(window)}`);
    if (r.status !== 200) throw new Error(`snapshot: ${r.status} ${await r.text()}`);
    fs.writeFileSync(file, Buffer.from(await r.arrayBuffer()));
    return file;
  }

  async function size(w, h, window = "main") {
    await fetch(`${base}/size?window=${encodeURIComponent(window)}&w=${w}&h=${h}`, { method: "POST" });
    await sleep(600);
  }

  async function opened() {
    const t = await (await fetch(`${base}/opened`)).text();
    return t ? t.split("\n") : [];
  }

  async function windows() {
    return (await fetch(`${base}/windows`)).json();
  }

  async function ready(ms = 120000) {
    const end = Date.now() + ms;
    while (Date.now() < end) {
      if (await windows().then((w) => w.includes("main"), () => false)) return true;
      await sleep(500);
    }
    return false;
  }

  return { ev, until, snap, size, opened, windows, ready, sleep };
}

/** Page helpers, put in the page by `install` (window.__e2e): find by text, click, fill a Solid input. */
export const PAGE_HELPERS = `
window.__e2e = {
  visible(el) { const r = el.getBoundingClientRect(); return r.width > 0 && r.height > 0 && getComputedStyle(el).visibility !== "hidden"; },
  all(sel) { return [...document.querySelectorAll(sel)].filter((e) => this.visible(e)); },
  byText(text, sel = "button, [role=button], [role=menuitem], [role=tab], a, li, span, div, label") {
    const exact = this.all(sel).filter((e) => e.textContent.trim() === text);
    return exact.sort((a, b) => a.contains(b) ? 1 : b.contains(a) ? -1 : 0)[exact.length - 1] ?? exact[0] ?? null;
  },
  byPrefix(text, sel = "button, [role=button], [role=menuitem], [role=tab], a, li, span, div, label") {
    const hits = this.all(sel).filter((e) => e.textContent.trim().startsWith(text));
    return hits.sort((a, b) => a.contains(b) ? 1 : b.contains(a) ? -1 : 0)[hits.length - 1] ?? null;
  },
  sleep(ms) { return new Promise((r) => setTimeout(r, ms)); },
  byLabel(label) { return this.all("[aria-label]").find((e) => e.getAttribute("aria-label") === label) ?? this.all("[title]").find((e) => e.getAttribute("title") === label) ?? null; },
  // The events go out after the eval answered: a click that opens a modal dialog can hold the page's turn.
  click(el) {
    if (!el) throw new Error("nothing to click");
    setTimeout(() => this.clickNow(el), 0);
    return true;
  },
  // A click event alone (a button that toggles on pointer down and on click would toggle twice with click()).
  press(el) {
    if (!el) throw new Error("nothing to press");
    setTimeout(() => el.click(), 0);
    return true;
  },
  clickNow(el) {
    el.scrollIntoView({ block: "nearest" });
    const r = el.getBoundingClientRect();
    const o = { bubbles: true, cancelable: true, view: window, clientX: r.x + r.width / 2, clientY: r.y + r.height / 2, button: 0 };
    el.dispatchEvent(new PointerEvent("pointerdown", { ...o, pointerId: 1 }));
    el.dispatchEvent(new MouseEvent("mousedown", o));
    el.dispatchEvent(new PointerEvent("pointerup", { ...o, pointerId: 1 }));
    el.dispatchEvent(new MouseEvent("mouseup", o));
    el.dispatchEvent(new MouseEvent("click", o));
    return true;
  },
  fill(el, value) {
    if (!el) throw new Error("nothing to fill");
    el.focus();
    const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(proto, "value").set.call(el, value);
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
    return true;
  },
  key(key, el = document.activeElement || document.body) {
    for (const type of ["keydown", "keyup"]) el.dispatchEvent(new KeyboardEvent(type, { key, bubbles: true, cancelable: true }));
  },
  type(text, el = document.activeElement || document.body) {
    for (const ch of text) {
      el.dispatchEvent(new KeyboardEvent("keydown", { key: ch, bubbles: true, cancelable: true }));
      el.dispatchEvent(new KeyboardEvent("keypress", { key: ch, bubbles: true, cancelable: true }));
      el.dispatchEvent(new KeyboardEvent("keyup", { key: ch, bubbles: true, cancelable: true }));
    }
  },
  invoke(cmd, args = {}) { return window.__TAURI_INTERNALS__.invoke(cmd, args); },
  box(el) { const r = el.getBoundingClientRect(); return { x: r.x, y: r.y, width: r.width, height: r.height, dpr: devicePixelRatio, vw: innerWidth, vh: innerHeight }; },
};
true;
`;

// Page-side helpers of the steps (on top of driver.mjs's).
export const STEP_HELPERS = `
Object.assign(window.__e2e, {
  legend() { return document.querySelector("[class*=legend]")?.innerText.replace(/\\n/g, " ") ?? ""; },
  badge() { return document.querySelector("[data-qa-id=data-delay-badge]")?.innerText.trim() ?? ""; },
  row(symbol) { return document.querySelector('.watchlist-row[data-symbol-full="' + symbol + '"]'); },
  async settings(tab) {
    if (!document.querySelector(".app-settings-dialog")) {
      this.click(this.byLabel("Account menu"));
      await this.sleep(500);
      this.click(this.all("[role=menuitem]").find((e) => e.textContent.trim().startsWith("App settings")));
      await this.sleep(900);
    }
    [...document.querySelectorAll(".app-settings-tab")].find((b) => b.textContent.trim() === tab).click();
    await this.sleep(700);
    return document.querySelector(".app-settings-dialog")?.innerText ?? "";
  },
  closeSettings() { document.querySelector(".app-settings-close")?.click(); },
  // Pixels of the price axis near a colour (the bid and ask lines' labels).
  axisPixels(hex) {
    const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
    let n = 0;
    for (const c of document.querySelectorAll("canvas")) {
      if (c.width > 400 || c.height < 400) continue;
      const data = c.getContext("2d")?.getImageData(0, 0, c.width, c.height).data;
      if (!data) continue;
      for (let i = 0; i < data.length; i += 4) if (Math.abs(data[i] - r) + Math.abs(data[i + 1] - g) + Math.abs(data[i + 2] - b) < 30 && data[i + 3] > 200) n++;
    }
    return n;
  },
});
true;
`;
