/*
 * Opt-in usage statistics, sent to the owner's market data hub (specs/usage-events.md, USEC-DOC; the hub's
 * specs/app-usage-events.md, USE-DOC). Nothing goes to upstream or to any third party (REQ-USEC-003).
 *
 *   - Off until the user switches them on (Settings > Service > Privacy); a choice made under upstream's default-on
 *     switch (`ot:analytics-enabled`) does not carry over (REQ-USEC-001).
 *   - Only while signed in to the hub, with the session's token; never a pasted token. Signing out (or switching
 *     account) drops the queue (REQ-USEC-002). Desktop: the backend posts the batch (`hub_app_events`, through the
 *     proxy of Settings > Network). Browser version: the page hands it to its web server (`/hub/v1/app-events`),
 *     which sends it with the user's own token (WEBB-DOC REQ-WEBB-020).
 *   - Only the hub's catalogued events, with only their catalogued keys and values (usage-catalogue.v1.json, a copy
 *     of the hub's webapp/internal/appevents/catalogue.v1.json); anything else is dropped before queueing
 *     (REQ-USEC-004). The catalogue allows `app_opened.screen_width`; the fork's spec sends no screen size, so it is
 *     never set here. No install id, no IP consent flag.
 *   - Batched: 30 s after the first queued event, at 50 events, and when the window hides; at most 200 waiting
 *     (oldest dropped), 100 per batch (REQ-USEC-005).
 *   - Never blocking: sends run in the background and their outcome is never shown; one retry at most; `429` waits
 *     its `Retry-After`; `401`/`403` drops the batch, and `403` stops sending until the next sign-in (REQ-USEC-006).
 *
 * Error reports and the AI assistant's conversations carry free text and are never sent: their events are not in the
 * catalogue. Errors stay in the window for Copy diagnostic info (src/data/error-reports.ts).
 */
import { createSignal } from "solid-js";
import * as kv from "./kv";
import { commands } from "../bindings";
import { embedConfig } from "../embed/config";
import { hubBaseUrl, hubFetch, hubSession, isHubWeb, onHubSessionChange } from "./hub/session";
import catalogue from "./usage-catalogue.v1.json";

const VERSION = (import.meta.env.VITE_APP_VERSION as string | undefined) ?? "";

/** The fork's switch; upstream's key is never read. */
const ENABLED_KEY = "ot:hub-usage-stats";
export const FLUSH_MS = 30_000;
export const FLUSH_AT = 50;
export const MAX_QUEUE = 200;
export const MAX_BATCH = 100;
const REPEAT_MS = 30_000;

type Value = string | number | boolean;
type Props = Record<string, unknown>;
export type UsageEvent = { event: string; timestamp: string; properties: Record<string, Value> };

// ── the catalogue (the hub's, authoritative)

type PropRule = { type: "words"; list?: string; values?: string[] } | { type: "bool" } | { type: "int"; min: number; max: number };
const LISTS = catalogue.lists as Record<string, string[]>;
const EVENTS = catalogue.events as Record<string, Record<string, PropRule>>;
/** Catalogued properties the fork never sends (REQ-USEC-004: no screen size). */
const NEVER_SENT: Record<string, string[]> = { app_opened: ["screen_width"] };

function valueOk(rule: PropRule, v: unknown): boolean {
  switch (rule.type) {
    case "bool":
      return typeof v === "boolean";
    case "int":
      return typeof v === "number" && Number.isInteger(v) && v >= rule.min && v <= rule.max;
    case "words": {
      const words = rule.values ?? (rule.list ? LISTS[rule.list] : undefined) ?? [];
      return typeof v === "string" && words.includes(v);
    }
  }
}

/** The event as sent, or null when the catalogue does not allow it: an unknown event, an unknown or never-sent
 *  key, or a value out of its list or range. `undefined` / `null` properties are left out. */
export function checkEvent(event: string, props: Props): Record<string, Value> | null {
  const rules = Object.prototype.hasOwnProperty.call(EVENTS, event) ? EVENTS[event] : undefined;
  if (!rules) return null;
  const out: Record<string, Value> = {};
  for (const [k, v] of Object.entries(props)) {
    if (v === undefined || v === null) continue;
    const rule = Object.prototype.hasOwnProperty.call(rules, k) ? rules[k] : undefined;
    if (!rule || NEVER_SENT[event]?.includes(k) || !valueOk(rule, v)) return null;
    out[k] = v as Value;
  }
  return out;
}

// ── state

const EMBED = embedConfig();
const [enabled, setEnabledSignal] = createSignal(kv.getItem(ENABLED_KEY) === "true");

/** Whether usage statistics are sent (the Settings switch). */
export const analyticsEnabled = enabled;

/** Whether this window can send statistics at all (an embedded chart never does). */
export const analyticsAvailable = (): boolean => !EMBED;

const queue: UsageEvent[] = [];
let timer: ReturnType<typeof setTimeout> | undefined;
/** No send before this time (a `429`'s `Retry-After`). */
let blockedUntil = 0;
/** The hub refused this app's token (`403`): nothing more until the next sign-in. */
let refused = false;
let sending = false;
/** Per-run and per-30-s throttles (REQ-USEC-004.A4). */
const shownScreens = new Set<string>();
const lastAction = new Map<string, number>();

function clearTimer(): void {
  if (timer !== undefined) clearTimeout(timer);
  timer = undefined;
}

function drop(): void {
  queue.length = 0;
  clearTimer();
}

/** Switch usage statistics on or off; off drops what is waiting. */
export function setAnalyticsEnabled(on: boolean): void {
  kv.setItem(ENABLED_KEY, on ? "true" : "false");
  setEnabledSignal(on);
  if (!on) drop();
}

/** The hub's privacy page for the app (REQ-SITE-012): `<hub origin>/opentrader/privacy`; null without a hub. The
 *  browser version runs on `app.<hub host>`, so its hub is that host without `app.`. */
export function privacyUrl(): string | null {
  if (isHubWeb()) {
    if (typeof location === "undefined") return null;
    return `${location.protocol}//${location.host.replace(/^app\./, "")}/opentrader/privacy`;
  }
  const base = hubBaseUrl();
  if (!base) return null;
  try {
    return `${new URL(base).origin}/opentrader/privacy`;
  } catch {
    return null;
  }
}

function os(): string {
  const ua = typeof navigator === "undefined" ? "" : navigator.userAgent;
  if (/Windows/.test(ua)) return "Windows";
  if (/Android/.test(ua)) return "Android";
  if (/iPhone|iPad|iPod/.test(ua)) return "iOS";
  if (/Mac OS X/.test(ua)) return "macOS";
  if (/Linux/.test(ua)) return "Linux";
  return "Other";
}

/** At most once per run and screen (`beta_screen_shown`), once per 30 s for the same action (`beta_screen_action`). */
function throttled(event: string, props: Record<string, Value>, now: number): boolean {
  if (event === "beta_screen_shown") {
    const k = String(props.screen);
    if (shownScreens.has(k)) return true;
    shownScreens.add(k);
    return false;
  }
  if (event === "beta_screen_action") {
    const k = JSON.stringify(Object.entries(props).sort(([a], [b]) => a.localeCompare(b)));
    const t = lastAction.get(k);
    if (t !== undefined && now - t < REPEAT_MS) return true;
    lastAction.set(k, now);
  }
  return false;
}

/** Record one usage event: queued only when switched on, signed in, and allowed by the catalogue. */
export function track(event: string, props: Props = {}): void {
  if (EMBED || !enabled() || !hubSession().signedIn) return;
  const properties = checkEvent(event, props);
  if (!properties) return;
  const now = Date.now();
  if (throttled(event, properties, now)) return;
  if (queue.length >= MAX_QUEUE) queue.shift();
  queue.push({ event, timestamp: new Date(now).toISOString(), properties });
  if (queue.length >= FLUSH_AT) flush();
  else timer ??= setTimeout(flush, FLUSH_MS);
}

/** The events waiting (tests, diagnostics). */
export const queuedEvents = (): UsageEvent[] => queue.map((e) => ({ ...e, properties: { ...e.properties } }));

/** The batch's body: `app_version`, `os` and `events` only (REQ-USEC-004.A3). */
export function batchBody(events: UsageEvent[]): string {
  return JSON.stringify({ app_version: VERSION, os: os(), events });
}

/** The hub's answer: HTTP status (0 = not sent or not answered) and `Retry-After` seconds. */
type Answer = { status: number; retryAfter: number | null };

async function post(body: string): Promise<Answer> {
  if (isHubWeb()) {
    try {
      const r = await hubFetch("/v1/app-events", { method: "POST", headers: { "content-type": "application/json" }, body, keepalive: true });
      const ra = Number(r.headers.get("retry-after"));
      return { status: r.status, retryAfter: Number.isFinite(ra) && ra > 0 ? ra : null };
    } catch {
      return { status: 0, retryAfter: null };
    }
  }
  const address = hubBaseUrl();
  if (!address) return { status: 0, retryAfter: null };
  try {
    return await commands.hubAppEvents(address, body);
  } catch {
    return { status: 0, retryAfter: null };
  }
}

/** Send what is waiting, in the background. */
export function flush(): void {
  clearTimer();
  if (sending || queue.length === 0) return;
  if (refused || !enabled() || !hubSession().signedIn) return void drop();
  const now = Date.now();
  if (now < blockedUntil) {
    timer = setTimeout(flush, blockedUntil - now);
    return;
  }
  const batch = queue.splice(0, MAX_BATCH);
  sending = true;
  void sendBatch(batch).finally(() => {
    sending = false;
    if (queue.length > 0) timer ??= setTimeout(flush, Math.max(FLUSH_MS, blockedUntil - Date.now()));
  });
}

/** Events already sent once and failed: dropped when they fail again (REQ-USEC-006.A2). */
const retried = new WeakSet<UsageEvent>();

async function sendBatch(batch: UsageEvent[]): Promise<void> {
  const a = await post(batchBody(batch));
  if (a.status >= 200 && a.status < 300) return;
  if (a.status === 401) return;
  if (a.status === 403) {
    refused = true;
    drop();
    return;
  }
  if (a.status === 429) {
    // not a failure of the batch: it waits for the hub's Retry-After
    blockedUntil = Date.now() + (a.retryAfter ?? FLUSH_MS / 1000) * 1000;
    requeue(batch);
    return;
  }
  // 5xx, a timeout, offline: once more with the next send, then dropped.
  const fresh = batch.filter((e) => !retried.has(e));
  for (const e of fresh) retried.add(e);
  requeue(fresh);
}

/** Events go back to the front of the queue (still at most MAX_QUEUE: the oldest go). */
function requeue(events: UsageEvent[]): void {
  if (events.length === 0 || refused || !enabled() || !hubSession().signedIn) return;
  queue.unshift(...events);
  while (queue.length > MAX_QUEUE) queue.shift();
}

let started = false;

/** Start: sign-out drops the queue, sign-in lifts a hub refusal, a hidden window or closing app sends what waits. */
export function initAnalytics(): void {
  if (started || EMBED) return;
  started = true;
  onHubSessionChange((change) => {
    if (change === "signed-out" || change === "account-switched") drop();
    if (change === "signed-in" || change === "account-switched") refused = false;
  });
  if (typeof document !== "undefined") {
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "hidden") flush();
    });
  }
  if (typeof window !== "undefined") window.addEventListener("pagehide", () => flush());
  track("app_opened", isHubWeb() ? {} : { first_launch: kv.startedEmpty() });
}

/** Test hook: back to a fresh run. */
export function resetAnalyticsForTest(): void {
  drop();
  blockedUntil = 0;
  refused = false;
  sending = false;
  shownScreens.clear();
  lastAction.clear();
  started = false;
}
