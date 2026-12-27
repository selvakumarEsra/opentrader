/*
 * The server clock (#422): the time of the servers the data comes from, which the app keeps
 * (src-tauri/crates/core/src/clock.rs), so a computer whose clock is wrong still shows the right countdown, market
 * status and session day. Read serverNow() wherever the market's time is meant; Date.now() stays for what is about
 * this computer (timers, caches, how long ago something happened here).
 *
 * The window measures its own offset from the app's reading and the round trip: in the web build the app is a server
 * on another computer. Between readings it runs on performance.now(), so a change of the computer's clock does not
 * move it. Without a server time (no answer yet, none given), it is the computer's clock.
 */
import { commands, events } from "../bindings";
import { isIndianSymbol } from "./india-symbols";

/** Server milliseconds minus performance.now(), of other symbols and of Indian ones; null: the computer's clock. The
 *  time follows the symbol (specs/upstream-sync.md REQ-UPS-006, specs/india-hub-market.md REQ-INHUB-007): an Indian
 *  symbol reads the hub's time, any other (or none) the gateway's; the app picks the other server's, then a plugin's,
 *  when one has given none. */
let base: number | null = null;
let indiaBase: number | null = null;
let started = false;

/** How often the window reads the app's clock again (the app tells the desktop window of a change at once). */
const RESYNC_MS = 10 * 60_000;

const baseFor = (symbol?: string | null): number | null => (isIndianSymbol(symbol) ? indiaBase : base);

/** The server time of `symbol`'s market (none: the gateway's), UNIX milliseconds. */
export function serverNow(symbol?: string | null): number {
  start();
  const b = baseFor(symbol);
  return b === null ? Date.now() : b + performance.now();
}

/** The server time, UNIX seconds (with fractions). */
export function serverNowSec(symbol?: string | null): number {
  return serverNow(symbol) / 1000;
}

/** How far the computer's clock is behind the server's, in milliseconds (0 without a server time). */
export function serverClockOffset(symbol?: string | null): number {
  const b = baseFor(symbol);
  return b === null ? 0 : Math.round(b + performance.now() - Date.now());
}

/** The base a reading `now` (server ms, `source` null: none) gives, asked at `sent` and answered at `came`
 *  (performance.now()): the server's time is taken at the middle of the round trip. */
export function baseOf(now: number | null, source: string | null, sent: number, came: number): number | null {
  return source === null || now === null || !Number.isFinite(now) ? null : now + (came - sent) / 2 - came;
}

async function sync(): Promise<void> {
  try {
    const sent = performance.now();
    const r = await commands.serverClock();
    const came = performance.now();
    base = baseOf(r.now, r.source, sent, came);
    indiaBase = r.india ? baseOf(r.india.now, r.india.source, sent, came) : base;
  } catch {
    // The last reading stands; without one, the computer's clock.
  }
}

function start(): void {
  if (started || typeof window === "undefined") return;
  started = true;
  void sync();
  window.setInterval(() => void sync(), RESYNC_MS);
  if ("__TAURI_INTERNALS__" in window) void events.serverClockChanged.listen(() => void sync());
}
