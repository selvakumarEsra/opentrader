import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

// specs/usage-events.md (USEC-DOC): opt-in usage events to the hub, against a stub hub (the desktop backend's command
// and the web server's /hub relay stubbed; the Rust side is tested in src-tauri/src/hub_session.rs).

const store = new Map<string, string>();
vi.mock("../kv", () => ({
  getItem: (k: string) => store.get(k) ?? null,
  setItem: (k: string, v: string) => void store.set(k, v),
  startedEmpty: () => false,
}));
vi.mock("../../embed/config", () => ({ embedConfig: () => null }));

type Answer = { status: number; retryAfter: number | null };
const hub = {
  signedIn: true,
  web: false,
  address: "https://hub.example" as string | null,
  answer: (): Answer | Promise<Answer> => ({ status: 202, retryAfter: null }),
  sent: [] as { address: string; body: string }[],
  webSent: [] as { path: string; init: RequestInit }[],
  listeners: [] as ((c: string) => void)[],
};
vi.mock("../../bindings", () => ({
  commands: {
    hubAppEvents: async (address: string, body: string) => {
      hub.sent.push({ address, body });
      return hub.answer();
    },
  },
}));
vi.mock("../hub/session", () => ({
  hubSession: () => ({ signedIn: hub.signedIn }),
  isHubWeb: () => hub.web,
  hubBaseUrl: () => (hub.web ? "/hub" : hub.address),
  onHubSessionChange: (fn: (c: string) => void) => {
    hub.listeners.push(fn);
    return () => {};
  },
  hubFetch: async (path: string, init: RequestInit) => {
    hub.webSent.push({ path, init });
    const a = await hub.answer();
    return new Response(null, { status: a.status, headers: a.retryAfter ? { "retry-after": String(a.retryAfter) } : {} });
  },
}));

let a: typeof import("../analytics");

async function fresh(): Promise<void> {
  vi.resetModules();
  a = await import("../analytics");
  a.initAnalytics();
}

/** Lets the background send settle. */
const settle = async () => {
  for (let i = 0; i < 5; i++) await Promise.resolve();
};

beforeEach(async () => {
  vi.useFakeTimers();
  store.clear();
  Object.assign(hub, { signedIn: true, web: false, address: "https://hub.example", sent: [], webSent: [], listeners: [] });
  hub.answer = () => ({ status: 202, retryAfter: null });
  await fresh();
});

afterEach(() => {
  vi.useRealTimers();
});

const on = () => a.setAnalyticsEnabled(true);

describe("REQ-USEC-001 off until switched on", () => {
  it("A1 off on a new install and on one whose upstream switch says on; nothing queued", async () => {
    expect(a.analyticsEnabled()).toBe(false);
    store.set("ot:analytics-enabled", "true");
    await fresh();
    expect(a.analyticsEnabled()).toBe(false);
    a.track("beta_screen_shown", { screen: "themes" });
    expect(a.queuedEvents()).toEqual([]);
  });

  it("A2 on queues beta_screen_shown; off empties the queue and queues nothing more", () => {
    on();
    a.track("beta_screen_shown", { screen: "themes" });
    expect(a.queuedEvents().map((e) => e.event)).toContain("beta_screen_shown");
    a.setAnalyticsEnabled(false);
    expect(a.queuedEvents()).toEqual([]);
    a.track("beta_screen_shown", { screen: "desk" });
    expect(a.queuedEvents()).toEqual([]);
  });

  it("A3 the choice is kept in the app's store and read at the next start", async () => {
    on();
    expect(store.get("ot:hub-usage-stats")).toBe("true");
    await fresh();
    expect(a.analyticsEnabled()).toBe(true);
  });

  it("A4 the privacy link is the hub's /opentrader/privacy, never opentrader.markets", () => {
    expect(a.privacyUrl()).toBe("https://hub.example/opentrader/privacy");
    hub.address = null;
    expect(a.privacyUrl()).toBeNull();
  });
});

describe("REQ-USEC-002 only to the hub, only while signed in", () => {
  it("A1 signed out, nothing is queued or sent", () => {
    on();
    hub.signedIn = false;
    a.track("beta_screen_shown", { screen: "themes" });
    expect(a.queuedEvents()).toEqual([]);
    vi.advanceTimersByTime(60_000);
    expect(hub.sent).toEqual([]);
  });

  it("A2 a flushed batch is one request to the hub through the backend (session token there)", async () => {
    on();
    a.track("screener_opened");
    a.flush();
    await settle();
    expect(hub.sent).toHaveLength(1);
    expect(hub.sent[0].address).toBe("https://hub.example");
  });

  it("A3 signing out with 5 queued leaves the queue empty; they are not sent after a later sign-in", async () => {
    on();
    for (const s of ["themes", "desk", "script_lab"]) a.track("beta_screen_shown", { screen: s });
    a.track("screener_opened");
    a.track("screener_switched", { to: "etf" });
    expect(a.queuedEvents()).toHaveLength(5);
    for (const fn of hub.listeners) fn("signed-out");
    expect(a.queuedEvents()).toEqual([]);
    for (const fn of hub.listeners) fn("signed-in");
    vi.advanceTimersByTime(60_000);
    await settle();
    expect(hub.sent).toEqual([]);
  });

  it("A4 browser version: the batch goes to the web server's /hub relay, not the hub's origin", async () => {
    hub.web = true;
    on();
    a.track("screener_opened");
    a.flush();
    await settle();
    expect(hub.sent).toEqual([]);
    expect(hub.webSent.map((s) => s.path)).toEqual(["/v1/app-events"]);
    expect(hub.webSent[0].init.method).toBe("POST");
    a.setAnalyticsEnabled(false);
    a.track("screener_opened");
    a.flush();
    await settle();
    expect(hub.webSent).toHaveLength(1);
  });
});

describe("REQ-USEC-003 nothing to upstream or a third party", () => {
  it("A1 the module names no upstream or analytics host", async () => {
    // @ts-expect-error node builtin
    const fs = await import("node:fs");
    const src: string = fs.readFileSync(new URL("../analytics.ts", import.meta.url), "utf8");
    expect(src).not.toMatch(/opentrader\.markets|posthog\.com|\/ingest|VITE_POSTHOG_KEY/);
  });

  it("A2 error reports and the assistant's events are never queued", () => {
    on();
    a.track("app_error", { kind: "error", message: "boom" });
    a.track("$ai_generation", { $ai_input: "hello" });
    a.track("assistant_feedback", { rating: "good" });
    expect(a.queuedEvents().filter((e) => e.event !== "app_opened")).toEqual([]);
  });
});

describe("REQ-USEC-004 catalogue only", () => {
  it("A1 an event with a ticker queues nothing", () => {
    on();
    a.track("beta_screen_action", { screen: "themes", action: "company_opened", ticker: "NSE:RELIANCE" });
    expect(a.queuedEvents()).toEqual([]);
  });

  it("A2 an event out of the catalogue queues nothing", () => {
    on();
    a.track("layout_saved", { tabs: 3 });
    expect(a.queuedEvents()).toEqual([]);
  });

  it("A3 a batch has app_version, os and events; each event event, timestamp and properties", async () => {
    on();
    a.track("live_offer_sign_in", { outcome: "done", beta: true });
    a.track("live_offer_sign_in", { outcome: "done", beta: true, provider: "x" }); // the hub has no `provider`
    a.flush();
    await settle();
    const body = JSON.parse(hub.sent[0].body);
    expect(Object.keys(body).sort()).toEqual(["app_version", "events", "os"]);
    expect(body.events).toHaveLength(1);
    for (const e of body.events) {
      expect(Object.keys(e).sort()).toEqual(["event", "properties", "timestamp"]);
      expect(e.timestamp).toMatch(/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/);
    }
    expect(hub.sent[0].body).not.toMatch(/distinct_id|ip_consent|screen_width/);
  });

  it("A4 a repeated beta_screen_action once per 30 s; beta_screen_shown once per run and screen", () => {
    on();
    const act = { screen: "themes", action: "group_opened", kind: "tag" };
    a.track("beta_screen_action", act);
    a.track("beta_screen_action", act);
    vi.advanceTimersByTime(29_000);
    a.track("beta_screen_action", act);
    a.track("beta_screen_shown", { screen: "desk" });
    a.track("beta_screen_shown", { screen: "desk" });
    const count = (ev: string) => a.queuedEvents().filter((e) => e.event === ev).length;
    expect(count("beta_screen_action")).toBe(1);
    expect(count("beta_screen_shown")).toBe(1);
    vi.advanceTimersByTime(2_000);
    a.track("beta_screen_action", act);
    expect(hub.sent.length + count("beta_screen_action")).toBeGreaterThanOrEqual(1);
  });

  it("A5 screener_changed with a field outside the screener catalogue is rejected", async () => {
    on();
    a.track("screener_changed", { screener: "stock", change: "filter_added", field: "RELIANCE" });
    expect(a.queuedEvents()).toEqual([]);
    a.flush();
    await settle();
    expect(hub.sent).toEqual([]);
    a.track("screener_changed", { screener: "stock", change: "filter_added", field: "MarketCap" });
    expect(a.queuedEvents()).toHaveLength(1);
  });

  it("app_opened never carries a screen size (fork rule, though the hub's catalogue allows it)", () => {
    expect(a.checkEvent("app_opened", { screen_width: 1900 })).toBeNull();
    expect(a.checkEvent("app_opened", { first_launch: true })).toEqual({ first_launch: true });
  });
});

describe("REQ-USEC-005 batches", () => {
  it("A1 ten events within 30 s are one request", async () => {
    on();
    for (let i = 0; i < 10; i++) a.track("screener_switched", { to: i % 2 ? "etf" : "stock" });
    expect(hub.sent).toHaveLength(0);
    vi.advanceTimersByTime(30_000);
    await settle();
    expect(hub.sent).toHaveLength(1);
    expect(JSON.parse(hub.sent[0].body).events).toHaveLength(10);
  });

  it("A2 the 51st event within 30 s makes at most two requests in all", async () => {
    on();
    for (let i = 0; i < 51; i++) a.track("screener_opened");
    await settle();
    vi.advanceTimersByTime(30_000);
    await settle();
    expect(hub.sent.length).toBeLessThanOrEqual(2);
    expect(hub.sent.flatMap((s) => JSON.parse(s.body).events)).toHaveLength(51);
  });

  it("A3 with the hub unreachable the queue holds at most 200, the 201st replacing the oldest", async () => {
    on();
    hub.answer = () => new Promise<Answer>(() => {}); // never answers: the first batch stays under way
    for (let i = 0; i < 260; i++) a.track("screener_opened");
    expect(a.queuedEvents().length).toBeLessThanOrEqual(a.MAX_QUEUE);
    const before = a.queuedEvents();
    a.track("screener_switched", { to: "etf" });
    const after = a.queuedEvents();
    expect(after.length).toBe(before.length === a.MAX_QUEUE ? a.MAX_QUEUE : before.length + 1);
    expect(after[after.length - 1].event).toBe("screener_switched");
  });
});

describe("REQ-USEC-006 never blocking", () => {
  it("A1 a hub taking 30 s to answer does not hold the app", () => {
    on();
    hub.answer = () => new Promise<Answer>((r) => setTimeout(() => r({ status: 202, retryAfter: null }), 30_000));
    const t0 = performance.now();
    for (let i = 0; i < 60; i++) a.track("screener_opened");
    a.flush();
    expect(performance.now() - t0).toBeLessThan(50);
  });

  it("A2 a 500 or no answer is retried once at most, silently", async () => {
    on();
    const errors = vi.spyOn(console, "error");
    hub.answer = () => ({ status: 500, retryAfter: null });
    a.track("screener_opened");
    a.flush();
    await settle();
    for (let i = 0; i < 4; i++) {
      vi.advanceTimersByTime(30_000);
      await settle();
    }
    expect(hub.sent).toHaveLength(2);
    expect(errors).not.toHaveBeenCalled();
  });

  it("A3 a 429 with Retry-After 120 makes no request for 120 s", async () => {
    on();
    hub.answer = () => ({ status: 429, retryAfter: 120 });
    a.track("screener_opened");
    a.flush();
    await settle();
    hub.answer = () => ({ status: 202, retryAfter: null });
    a.track("screener_switched", { to: "etf" });
    a.flush();
    vi.advanceTimersByTime(119_000);
    await settle();
    expect(hub.sent).toHaveLength(1);
    vi.advanceTimersByTime(2_000);
    await settle();
    expect(hub.sent).toHaveLength(2);
  });

  it("A4 a 403 app_token_required drops the batch and stops until the next sign-in", async () => {
    on();
    hub.answer = () => ({ status: 403, retryAfter: null });
    a.track("screener_opened");
    a.flush();
    await settle();
    expect(a.queuedEvents()).toEqual([]);
    hub.answer = () => ({ status: 202, retryAfter: null });
    a.track("screener_switched", { to: "etf" });
    a.flush();
    vi.advanceTimersByTime(120_000);
    await settle();
    expect(hub.sent).toHaveLength(1);
    for (const fn of hub.listeners) fn("signed-in");
    a.track("screener_switched", { to: "stock" });
    a.flush();
    await settle();
    expect(hub.sent).toHaveLength(2);
  });
});
