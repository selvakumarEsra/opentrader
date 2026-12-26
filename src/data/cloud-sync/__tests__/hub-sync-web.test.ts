/*
 * Account sync in the browser version (specs/account-sync.md): calls through the web server, which attaches the
 * user's hub token (REQ-ASYNC-001); one tab of the browser syncs (REQ-ASYNC-007.A2); signing out removes the synced
 * data from the browser only after the user confirms (REQ-ASYNC-011.A3, A4).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

class MemoryStorage {
  m = new Map<string, string>();
  get length() {
    return this.m.size;
  }
  key(i: number) {
    return [...this.m.keys()][i] ?? null;
  }
  getItem(k: string) {
    return this.m.get(k) ?? null;
  }
  setItem(k: string, v: string) {
    this.m.set(k, String(v));
  }
  removeItem(k: string) {
    this.m.delete(k);
  }
  clear() {
    this.m.clear();
  }
}
const storage = new MemoryStorage();
vi.stubGlobal("localStorage", storage);
vi.stubGlobal("document", { addEventListener: () => {}, visibilityState: "visible" });
vi.stubGlobal("location", { origin: "https://app.example", search: "", hash: "" });
vi.mock("../../alert-store", () => ({ alertStore: { claimUnowned: () => {} } }));

/** The web server: its answers by path, and what the page sent. */
const server = { calls: [] as { url: string; init: RequestInit; keysThen: string[] }[], answer: (_url: string) => new Response("{}") };

beforeEach(() => {
  vi.resetModules();
  vi.stubEnv("MODE", "web");
  storage.clear();
  server.calls.length = 0;
  vi.stubGlobal("fetch", async (url: string, init: RequestInit = {}) => {
    server.calls.push({ url, init, keysThen: [...storage.m.keys()] });
    return server.answer(url);
  });
});
afterEach(() => {
  vi.unstubAllEnvs();
});

describe("account sync in the browser version", () => {
  // REQ-ASYNC-001: the page holds no hub token; the web server's /hub/app/v1/sync attaches it
  it("calls the hub's sync through the web server, with no token of its own", async () => {
    server.answer = (url) =>
      url.startsWith("/hub/app/v1/sync?")
        ? new Response(JSON.stringify({ rev: 9, epoch: 2, items: [{ key: "ot:theme", rev: 9, value: '"dark"' }], more: false }), { status: 200 })
        : new Response(JSON.stringify({ code: "RATE_LIMITED", error: "Daily writes used up.", ref: "r" }), { status: 429, headers: { "Retry-After": "3600" } });
    const { hubTransport, HubSyncError } = await import("../hub");
    expect(await hubTransport.read(5)).toEqual({ rev: 9, epoch: 2, items: [{ key: "ot:theme", rev: 9, value: '"dark"' }], more: false });
    expect(server.calls[0].url).toBe("/hub/app/v1/sync?since=5");
    expect(server.calls[0].init.credentials).toBe("same-origin");
    expect(new Headers(server.calls[0].init.headers).get("Authorization")).toBeNull();
    // REQ-ASYNC-014.A1: the web server passes the hub's Retry-After on.
    const refused = await hubTransport.write({ since: 9, epoch: 2, changes: [{ key: "ot:theme", value: '"light"' }] }).catch((e) => e);
    expect(refused).toBeInstanceOf(HubSyncError);
    expect(refused).toMatchObject({ kind: "rate-limited", retryAfter: 3600, message: "Daily writes used up." });
    expect(server.calls[1]).toMatchObject({ url: "/hub/app/v1/sync", init: { method: "POST", body: JSON.stringify({ since: 9, epoch: 2, changes: [{ key: "ot:theme", value: '"light"' }] }) } });
    // The hub out of reach (the web server's own 502).
    server.answer = () => new Response(JSON.stringify({ error: { code: "unreachable", message: "hub not reachable" } }), { status: 502 });
    await expect(hubTransport.state()).rejects.toMatchObject({ kind: "unreachable", message: "The hub could not be reached. Sync tries again in a minute." });
  });

  // REQ-ASYNC-011.A3, A4
  it("removes the synced data from the browser on sign-out only once the user confirmed", async () => {
    for (const [k, v] of Object.entries({ "ot:theme": '"dark"', "ot:watchlist:lists:v1": "{}", "ot:drawings:NSE:TCS": "[]", "ot:sync:state": "{}", "ot:tabs:main": "[]", "ot:sync:device": "{}" })) {
      storage.setItem(k, v);
    }
    server.answer = (url) => new Response(url === "/hub-auth/session" ? JSON.stringify({ signedIn: true, userId: "7", email: "a@x", scopes: ["sync:rw", "web"] }) : "{}");
    const session = await import("../../hub/session");
    await session.initHubSession();
    expect(session.hubSession().signedIn).toBe(true);
    const { signOutOfHub } = await import("../index");
    // Cancelled: still signed in, nothing removed.
    expect(await signOutOfHub(async () => false)).toBe(false);
    expect(session.hubSession().signedIn).toBe(true);
    expect(server.calls.some((c) => c.url === "/hub-auth/sign-out")).toBe(false);
    expect(storage.getItem("ot:theme")).toBe('"dark"');
    // Confirmed: the session ends at the web server first, then the synced keys and the sync state go.
    expect(await signOutOfHub(async () => true)).toBe(true);
    const out = server.calls.find((c) => c.url === "/hub-auth/sign-out")!;
    expect(out.keysThen).toContain("ot:theme");
    expect(session.hubSession().signedIn).toBe(false);
    expect([...storage.m.keys()].sort()).toEqual(["ot:sync:device", "ot:tabs:main"]);
  });
});

describe("one tab of the browser syncs", () => {
  // REQ-ASYNC-007.A2
  it("is the tab holding the lock; another takes over when it closes", async () => {
    // The browser's Web Locks: a lock is held until its callback's promise settles or its tab closes.
    const held = new Map<string, () => void>();
    const waiting: { name: string; cb: (l: unknown) => Promise<unknown> | undefined }[] = [];
    const grant = (name: string, cb: (l: unknown) => Promise<unknown> | undefined) => {
      let release = () => {};
      const done = new Promise<void>((r) => (release = r));
      held.set(name, release);
      void Promise.race([cb({ name }), done]).then(() => {
        held.delete(name);
        const next = waiting.findIndex((w) => w.name === name);
        if (next >= 0) grant(name, waiting.splice(next, 1)[0].cb);
      });
    };
    const locks = {
      request: async (name: string, a: unknown, b?: unknown) => {
        const [opts, cb] = (typeof a === "function" ? [{}, a] : [a, b]) as [{ ifAvailable?: boolean }, (l: unknown) => Promise<unknown> | undefined];
        if (!held.has(name)) return grant(name, cb);
        if (opts.ifAvailable) return void cb(null);
        waiting.push({ name, cb });
      },
    };
    vi.stubGlobal("navigator", { locks });
    vi.useFakeTimers();
    const tab1 = await import("../boot");
    expect(await tab1.holdSyncTab()).toBe(true);
    vi.resetModules();
    const tab2 = await import("../boot");
    expect(await tab2.holdSyncTab()).toBe(false);
    let started = false;
    tab2.waitSyncTab(() => (started = true));
    await vi.advanceTimersByTimeAsync(10_000);
    expect(started).toBe(false);
    // The first tab closes.
    held.get("ot-account-sync")!();
    await vi.advanceTimersByTimeAsync(5000);
    expect(started).toBe(true);
    vi.useRealTimers();
    vi.stubGlobal("navigator", undefined);
  });
});
