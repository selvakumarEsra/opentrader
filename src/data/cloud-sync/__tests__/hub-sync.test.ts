/*
 * Account sync against the market data hub (specs/account-sync.md, ASYNC-DOC), the app's side whole: the sync window,
 * the hub sign-in (data/hub/session.ts) and the hub's sync API, here an in-memory hub with the real hub's protocol
 * (fake-hub.ts). The desktop app's Rust command `hub_sync_call` is stood in for by a call to that hub with the
 * session's token.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fakeHub, type FakeHub } from "./fake-hub";

const env = vi.hoisted(() => ({
  hub: null as unknown as FakeHub,
  view: {} as Record<string, unknown>,
  token: "tA",
  onChange: null as ((e: { payload: { session: unknown } }) => void) | null,
  label: "main",
  /** Delay of each hub answer (ms), for a slow hub at start. */
  delay: 0,
  addresses: [] as string[],
}));

vi.mock("../../../bindings", () => ({
  commands: {
    hubSessionGet: async () => env.view,
    hubSignOut: async () => ({ ...env.view, signedIn: false, userId: null, email: null, name: null, scopes: [] }),
    hubSignIn: async () => ({ status: "ok", data: env.view }),
    hubSignInCancel: async () => {},
    hubAuthHeader: async () => null,
    hubAuthRetry: async () => null,
    hubSyncCall: async (address: string, method: string, path: string, body: string | null) => {
      env.addresses.push(address);
      if (env.delay) await new Promise((r) => setTimeout(r, env.delay));
      try {
        return { status: "ok", data: env.hub.handle(method, path, `Bearer ${env.token}`, body) };
      } catch {
        return { status: "error", error: "unreachable" };
      }
    },
  },
  events: {
    hubSessionChanged: {
      listen: async (fn: (e: { payload: { session: unknown } }) => void) => {
        env.onChange = fn;
        return () => {};
      },
    },
  },
}));
// The reactive build of Solid (the node build runs no effect): the sync follows the session through an effect.
const SOLID = "solid-js/dist/solid.js";
const SOLID_STORE = "solid-js/store/dist/store.js";
vi.mock("solid-js", () => import(/* @vite-ignore */ SOLID));
vi.mock("solid-js/store", () => import(/* @vite-ignore */ SOLID_STORE));
vi.mock("@tauri-apps/api/webviewWindow", () => ({ getCurrentWebviewWindow: () => ({ label: env.label }) }));
vi.mock("@tauri-apps/api/event", () => ({ emit: async () => {}, listen: async () => () => {} }));
vi.mock("../../alert-store", () => ({ alertStore: { claimUnowned: () => {} } }));

/** The page's storage and window, as the desktop app's main window has them. */
class MemoryStorage {
  private m = new Map<string, string>();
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
const localStorage = new MemoryStorage();
const page = Object.assign(new EventTarget(), { __TAURI_INTERNALS__: {} });
vi.stubGlobal("localStorage", localStorage);
vi.stubGlobal("window", page);
vi.stubGlobal("location", { search: "", hash: "", reload: () => {} });

const HUB = "https://hub.example";
const session = (userId: string, scopes = ["rest:read", "sync:rw"]) => ({
  signedIn: true, address: HUB, userId, email: `${userId}@example.com`, name: `User ${userId}`, scopes, persisted: true, message: null,
});
const SIGNED_OUT = { signedIn: false, address: null, userId: null, email: null, name: null, scopes: [], persisted: true, message: null };

type Sync = typeof import("../index");
type Kv = typeof import("../../kv");
type Boot = typeof import("../boot");
let sync: Sync;
let kv: Kv;
let boot: Boot;
/** Every run of the sync module in this test (a restart makes a new one). */
const runs: Sync[] = [];

/** The app quits: what the run had scheduled never runs. */
function quit(): void {
  vi.clearAllTimers();
  vi.resetModules();
}

/** Lets `ms` pass (timers and the promises they start). */
const pass = (ms = 0) => vi.advanceTimersByTimeAsync(ms);
/** Waits (in steps of 10 ms, 5 s at most) until `cond` holds. */
async function until(cond: () => boolean, what = "condition"): Promise<void> {
  for (let i = 0; i < 500 && !cond(); i++) await pass(10);
  if (!cond()) throw new Error(`timed out waiting for ${what} (status ${JSON.stringify(sync?.syncStatus())})`);
}

/** The app starts (again): fresh modules over the same saved values, the account's changes read first. */
async function start(o: { prepull?: boolean } = {}): Promise<void> {
  quit();
  kv = await import("../../kv");
  boot = await import("../boot");
  if (o.prepull !== false) await boot.prepullCloudSync();
  sync = await import("../index");
  runs.push(sync);
  await sync.startCloudSync();
  await pass(0);
}

/** A first sync answered `mode`, then up to date. */
async function join(mode: "combine" | "cloud" | "local" = "combine"): Promise<void> {
  await until(() => sync.syncStatus().kind === "choosing", "the first sync's question");
  await sync.finishFirstSync(mode);
  await until(() => sync.syncStatus().kind === "ok", "up to date");
  // This computer's line in the account's registry of computers goes out with the next send.
  await pass(3100);
  await until(() => sync.syncStatus().kind === "ok", "up to date");
}

const posts = () => env.hub.writes();
const sentKeys = (i: number) => (posts()[i].body as { changes: { key: string }[] }).changes.map((c) => c.key);

beforeEach(() => {
  vi.useFakeTimers();
  localStorage.clear();
  env.hub = fakeHub();
  env.hub.issue("tA", "7");
  env.token = "tA";
  env.view = session("7");
  env.label = "main";
  env.delay = 0;
  env.addresses.length = 0;
});

afterEach(async () => {
  // The runs' sync stops, so their timers and window listeners make no request in the next test.
  for (const r of runs.splice(0)) r.setSyncEnabled(false);
  await pass(0);
  vi.clearAllTimers();
  vi.useRealTimers();
});

describe("account sync through the hub", () => {
  // REQ-ASYNC-001.A1
  it("calls <hub>/app/v1/sync with the hub sign-in's token, and nothing of the community", async () => {
    await start();
    await join();
    const first = env.hub.log[0];
    expect(first.method).toBe("GET");
    expect(first.path).toBe("/app/v1/sync?since=0");
    expect(first.auth).toBe("Bearer tA");
    expect(new Set(env.addresses)).toEqual(new Set([HUB]));
    expect(env.hub.log.every((r) => r.path.startsWith("/app/v1/sync"))).toBe(true);
  });

  // REQ-ASYNC-001.A2
  it("makes no request while signed out, and says so", async () => {
    env.view = SIGNED_OUT;
    localStorage.setItem("ot:theme", '"dark"');
    await start();
    await pass(120_000);
    expect(env.hub.log).toEqual([]);
    expect(sync.syncStatus()).toEqual({ kind: "signed-out" });
  });

  // REQ-ASYNC-001.A3
  it("stops on NOT_ENTITLED and tries again only after the next sign-in", async () => {
    env.view = session("7", ["rest:read"]);
    await start();
    await pass(120_000);
    expect(env.hub.log).toEqual([]);
    expect(sync.syncStatus()).toMatchObject({ kind: "error", message: "This account has no sync access on the hub. Ask your hub admin." });
    // The session says sync:rw, the hub refuses it (the admin took it back).
    env.view = session("7");
    env.hub.issue("tA", "7", ["rest:read"]);
    env.onChange?.({ payload: { session: env.view } });
    await until(() => sync.syncStatus().kind === "error");
    expect(env.hub.log).toHaveLength(1);
    await pass(300_000);
    expect(env.hub.log).toHaveLength(1);
    // Signed in again, with the scope.
    env.hub.issue("tA", "7");
    env.onChange?.({ payload: { session: { ...session("7") } } });
    await until(() => sync.syncStatus().kind === "choosing");
    expect(env.hub.log).toHaveLength(2);
  });

  // REQ-ASYNC-003.A1, A3
  it("asks before a first sync with an account that holds something else, and sends nothing before the answer", async () => {
    env.hub.write("7", "ot:watchlist:lists:v1", JSON.stringify({ lists: [{ id: "w1", name: "Theirs", groups: [], extras: [{ ticker: "NSE:TCS" }] }] }));
    localStorage.setItem("ot:watchlist:lists:v1", JSON.stringify({ lists: [{ id: "w2", name: "Mine", groups: [], extras: [{ ticker: "NSE:INFY" }] }] }));
    await start();
    await until(() => sync.syncStatus().kind === "choosing");
    expect(sync.firstSyncAsk()).toMatchObject({ cloudKeys: 1 });
    expect(sync.firstSyncAsk()!.differing).toBeGreaterThan(0);
    expect(sync.plainFirstSync(sync.firstSyncAsk()!)).toBeNull();
    await pass(60_000);
    expect(posts()).toEqual([]);
    // "Don't sync": off here; on again, it asks again.
    await sync.finishFirstSync("off");
    await pass(0);
    expect(sync.syncOn()).toBe(false);
    expect(sync.syncStatus().kind).toBe("off");
    sync.setSyncEnabled(true);
    await until(() => sync.syncStatus().kind === "choosing");
    expect(posts()).toEqual([]);
  });

  // REQ-ASYNC-004.A1
  it("sends three changes made 1 s apart in one write, 3 s after the last", async () => {
    await start();
    await join();
    const before = posts().length;
    for (const t of ['"dark"', '"light"', '"dark"']) {
      kv.setItem("ot:theme", t);
      await pass(1000);
    }
    await pass(1900);
    expect(posts().length).toBe(before);
    await pass(200);
    expect(posts().length).toBe(before + 1);
    expect(sentKeys(before)).toEqual(["ot:theme"]);
  });

  // REQ-ASYNC-004.A2
  it("sends a drawing dragged for 30 s at least twice, the first within 15 s", async () => {
    await start();
    await join();
    const before = posts().length;
    const t0 = Date.now();
    for (let i = 0; i < 60; i++) {
      kv.setItem("ot:drawings:NSE:RELIANCE", JSON.stringify([{ id: "d1", x: i }]));
      await pass(500);
    }
    const drags = posts().slice(before);
    expect(drags.length).toBeGreaterThanOrEqual(2);
    expect(drags[0].at - t0).toBeLessThanOrEqual(15_000);
  });

  // REQ-ASYNC-004.A3
  it("sends 450 changed keys as writes of 200, 200 and 50", async () => {
    await start();
    await join();
    const before = posts().length;
    for (let i = 0; i < 450; i++) kv.setItem(`ot:drawings:NSE:S${i}`, "[]");
    await pass(3100);
    await until(() => sync.syncStatus().kind === "ok");
    expect(posts().slice(before).map((p) => (p.body as { changes: unknown[] }).changes.length)).toEqual([200, 200, 50]);
  });

  // REQ-ASYNC-004.A4
  it("leaves a 3 MB drawing out, lists it, and sends the rest", async () => {
    await start();
    await join();
    const before = posts().length;
    kv.setItem("ot:drawings:NSE:BIG", "x".repeat(3_000_000));
    kv.setItem("ot:theme", '"dark"');
    await pass(3100);
    await until(() => sync.syncStatus().kind === "ok");
    expect(posts().slice(before).flatMap((_, i) => sentKeys(before + i))).toEqual(["ot:theme"]);
    expect(sync.syncTooLarge()).toEqual(["ot:drawings:NSE:BIG"]);
  });

  // REQ-ASYNC-005.A1
  it("reads another computer's change within a minute, and at once on focus", async () => {
    await start();
    await join();
    env.hub.write("7", "ot:watchlist:settings", '{"a":1}');
    await pass(61_000);
    expect(kv.getItem("ot:watchlist:settings")).toBe('{"a":1}');
    env.hub.write("7", "ot:watchlist:settings", '{"a":2}');
    page.dispatchEvent(new Event("focus"));
    await pass(50);
    expect(kv.getItem("ot:watchlist:settings")).toBe('{"a":2}');
  });

  // REQ-ASYNC-005.A2
  it("opens with the account's changes when the hub answers within 1.5 s, and on time when it does not", async () => {
    await start();
    await join();
    env.hub.write("7", "ot:theme", '"light"');
    // Restart: the hub answers at once.
    quit();
    kv = await import("../../kv");
    boot = await import("../boot");
    await boot.prepullCloudSync();
    expect(kv.getItem("ot:theme")).toBe('"light"');
    // Restart: the hub takes 5 s.
    env.hub.write("7", "ot:theme", '"dark"');
    env.delay = 5000;
    quit();
    kv = await import("../../kv");
    boot = await import("../boot");
    const t0 = Date.now();
    let done = false;
    void boot.prepullCloudSync().then(() => (done = true));
    await pass(1500);
    expect(done).toBe(true);
    expect(Date.now() - t0).toBeLessThanOrEqual(1500);
    expect(kv.getItem("ot:theme")).toBe('"light"');
    await pass(4000);
    expect(kv.getItem("ot:theme")).toBe('"dark"');
  });

  // REQ-ASYNC-005.A3
  it("reads page after page while the answer says more, saving the revision after each", async () => {
    env.hub = fakeHub({ pageSize: 3 });
    env.hub.issue("tA", "7");
    await start();
    await join();
    for (let i = 0; i < 7; i++) env.hub.write("7", `ot:drawings:NSE:P${i}`, "[]");
    const revs: number[] = [];
    const set = localStorage.setItem.bind(localStorage);
    vi.spyOn(localStorage, "setItem").mockImplementation((k: string, v: string) => {
      if (k === "ot:sync:state") revs.push(JSON.parse(v).rev);
      set(k, v);
    });
    const from = env.hub.log.length;
    sync.syncNow();
    await until(() => sync.syncStatus().kind === "ok");
    vi.restoreAllMocks();
    const reads = env.hub.log.slice(from).filter((r) => r.method === "GET").map((r) => r.path);
    const r0 = Number(reads[0].split("=")[1]);
    expect(reads).toEqual([`/app/v1/sync?since=${r0}`, `/app/v1/sync?since=${r0 + 3}`, `/app/v1/sync?since=${r0 + 6}`]);
    expect(revs.slice(0, 3)).toEqual([r0 + 3, r0 + 6, r0 + 7]);
  });

  // REQ-ASYNC-006.A2
  it("reads, combines and sends again when the write is refused as behind", async () => {
    await start();
    await join();
    kv.setItem("ot:symbol-flags", '{"NSE:TCS":"red"}');
    env.hub.write("7", "ot:symbol-flags", '{"NSE:INFY":"blue"}');
    const before = posts().length;
    // The write goes out before this computer read the other's change.
    sync.syncNow();
    await until(() => sync.syncStatus().kind === "ok");
    expect(posts().length - before).toBeGreaterThanOrEqual(1);
    expect(JSON.parse(env.hub.value("7", "ot:symbol-flags")!)).toEqual({ "NSE:TCS": "red", "NSE:INFY": "blue" });
    expect(JSON.parse(kv.getItem("ot:symbol-flags")!)).toEqual({ "NSE:TCS": "red", "NSE:INFY": "blue" });
  });

  // REQ-ASYNC-006.A2 (the hub's 409 behind answer itself)
  it("follows a 409 behind refusal with a read and a write that succeeds", async () => {
    await start();
    await join();
    const before = posts().length;
    env.hub.force("POST", 409, "Another device changed these settings. Reading them again.", { behind: true, rev: 99, items: [] });
    kv.setItem("ot:theme", '"dark"');
    await pass(3100);
    await until(() => sync.syncStatus().kind === "ok");
    expect(posts().length - before).toBe(2);
    expect(env.hub.value("7", "ot:theme")).toBe('"dark"');
  });

  // REQ-ASYNC-006.A4
  it("shows an error after 3 refused attempts, and sends the keys at the next cycle", async () => {
    await start();
    await join();
    for (let i = 0; i < 3; i++) env.hub.force("POST", 409, "Another device changed these settings. Reading them again.", { behind: true, rev: 99, items: [] });
    kv.setItem("ot:theme", '"dark"');
    await pass(3100);
    await until(() => sync.syncStatus().kind === "error");
    expect(env.hub.value("7", "ot:theme")).toBeUndefined();
    await pass(61_000);
    await until(() => sync.syncStatus().kind === "ok");
    expect(env.hub.value("7", "ot:theme")).toBe('"dark"');
  });

  // REQ-ASYNC-007.A1
  it("syncs from the main window only: another window makes no request", async () => {
    env.label = "window-2";
    localStorage.setItem("ot:theme", '"dark"');
    await start();
    await pass(120_000);
    expect(env.hub.log).toEqual([]);
    expect(sync.syncWindow()).toBe(false);
  });

  // REQ-ASYNC-008.A1, REQ-ASYNC-014.A3
  it("keeps changes made with the hub out of reach, says so, and sends them at the next cycle", async () => {
    await start();
    await join();
    env.hub.setDown(true);
    kv.setItem("ot:theme", '"dark"');
    kv.setItem("ot:symbol-flags", '{"NSE:TCS":"red"}');
    kv.setItem("ot:notes:v1", '{"n":1}');
    await pass(3100);
    await until(() => sync.syncStatus().kind === "error");
    expect(sync.syncStatus()).toMatchObject({ message: "The hub could not be reached. Sync tries again in a minute." });
    env.hub.setDown(false);
    await pass(61_000);
    await until(() => sync.syncStatus().kind === "ok");
    for (const k of ["ot:theme", "ot:symbol-flags", "ot:notes:v1"]) expect(env.hub.value("7", k)).toBe(kv.getItem(k));
  });

  // REQ-ASYNC-008.A2
  it("sends at the next start a change made just before quitting", async () => {
    await start();
    await join();
    kv.setItem("ot:theme", '"dark"');
    await pass(1000);
    // Quits before the 3 s delay.
    await start();
    await until(() => env.hub.value("7", "ot:theme") === '"dark"', "the change sent");
    expect(sync.firstSyncAsk()).toBeNull();
  });

  // REQ-ASYNC-008.A3
  it("shows a 503 as an error and sends the same keys at the next cycle", async () => {
    await start();
    await join();
    env.hub.force("POST", 503, "The hub's storage is unavailable. Try again shortly.");
    kv.setItem("ot:theme", '"dark"');
    await pass(3100);
    await until(() => sync.syncStatus().kind === "error");
    expect(sync.syncStatus()).toMatchObject({ message: "The hub's storage is unavailable. Try again shortly." });
    await pass(61_000);
    await until(() => sync.syncStatus().kind === "ok");
    expect(env.hub.value("7", "ot:theme")).toBe('"dark"');
  });

  // REQ-ASYNC-011.A1
  it("signing in to another account sends nothing of the first before the second's answer, and asks", async () => {
    localStorage.setItem("ot:theme", '"dark"');
    await start();
    await join("local");
    expect(env.hub.value("7", "ot:theme")).toBe('"dark"');
    env.hub.issue("tB", "8");
    env.hub.write("8", "ot:watchlist:lists:v1", JSON.stringify({ lists: [{ id: "w9", name: "B", groups: [], extras: [{ ticker: "NSE:SBIN" }] }] }));
    localStorage.setItem("ot:watchlist:lists:v1", JSON.stringify({ lists: [{ id: "w1", name: "A", groups: [], extras: [{ ticker: "NSE:TCS" }] }] }));
    env.token = "tB";
    env.view = session("8");
    env.onChange?.({ payload: { session: env.view } });
    await until(() => sync.syncStatus().kind === "choosing");
    kv.setItem("ot:theme", '"light"');
    await pass(60_000);
    expect(env.hub.log.filter((r) => r.auth === "Bearer tB" && r.method === "POST")).toEqual([]);
    expect(env.hub.value("8", "ot:theme")).toBeUndefined();
    expect(boot.readSyncState()).toBeNull();
  });

  // REQ-ASYNC-011.A2
  it("reads nothing at start with another account's state, and drops it once the session is known", async () => {
    await start();
    await join();
    expect(boot.readSyncState()?.user).toBe(`7@${HUB}`);
    env.hub.issue("tB", "8");
    env.token = "tB";
    env.view = session("8");
    env.hub.log.length = 0;
    quit();
    kv = await import("../../kv");
    boot = await import("../boot");
    await boot.prepullCloudSync();
    expect(env.hub.log).toEqual([]);
    sync = await import("../index");
    runs.push(sync);
    await sync.startCloudSync();
    await until(() => sync.syncStatus().kind === "choosing" || sync.syncStatus().kind === "ok");
    expect(boot.readSyncState()?.user ?? null).not.toBe(`7@${HUB}`);
    expect(env.hub.log.every((r) => r.auth === "Bearer tB")).toBe(true);
  });

  // REQ-ASYNC-012.A1
  it("stops when another computer deleted the account's copy, tells the user, and keeps the values", async () => {
    localStorage.setItem("ot:theme", '"dark"');
    await start();
    await join("local");
    const told = vi.fn();
    sync.onSyncWiped(told);
    // Computer A deletes the copy.
    env.hub.account("7").epoch++;
    env.hub.account("7").docs.clear();
    await pass(61_000);
    expect(sync.syncStatus()).toEqual({ kind: "off" });
    expect(sync.syncOn()).toBe(false);
    expect(told).toHaveBeenCalledTimes(1);
    expect(boot.readSyncState()).toBeNull();
    expect(kv.getItem("ot:theme")).toBe('"dark"');
  });

  // REQ-ASYNC-012 (this computer deletes it)
  it("deletes the account's copy with DELETE <hub>/app/v1/sync and turns sync off here", async () => {
    await start();
    await join();
    await sync.deleteAccountCopy();
    await pass(0);
    expect(env.hub.log[env.hub.log.length - 1]).toMatchObject({ method: "DELETE", path: "/app/v1/sync" });
    expect(env.hub.account("7").epoch).toBe(1);
    expect(sync.syncOn()).toBe(false);
  });

  // REQ-ASYNC-012.A2
  it("stops on a 409 with only the new epoch, and does not try again", async () => {
    await start();
    await join();
    const told = vi.fn();
    sync.onSyncWiped(told);
    env.hub.force("POST", 409, "This account's synced copy was deleted.", { epoch: 5 });
    kv.setItem("ot:theme", '"dark"');
    await pass(3100);
    await until(() => sync.syncStatus().kind === "off");
    const n = posts().length;
    kv.setItem("ot:theme", '"light"');
    await pass(300_000);
    expect(posts().length).toBe(n);
    expect(told).toHaveBeenCalledTimes(1);
  });

  // REQ-ASYNC-014.A1
  it("makes no write for the Retry-After of a 429, and shows the hub's message", async () => {
    await start();
    await join();
    env.hub.force("POST", 429, "This account wrote its daily number of synced changes.", {}, "3600");
    kv.setItem("ot:theme", '"dark"');
    await pass(3100);
    await until(() => sync.syncStatus().kind === "error");
    expect(sync.syncStatus()).toMatchObject({ message: "This account wrote its daily number of synced changes." });
    const n = posts().length;
    kv.setItem("ot:theme", '"light"');
    await pass(3_590_000);
    expect(posts().length).toBe(n);
    await pass(70_000);
    await until(() => env.hub.value("7", "ot:theme") === '"light"', "the write after the wait");
  });

  // REQ-ASYNC-014.A2
  it("stops on 401 with the sign-in prompt, and resumes from the saved revision after signing in again", async () => {
    await start();
    await join();
    env.hub.expire("tA");
    kv.setItem("ot:theme", '"dark"');
    await pass(3100);
    await until(() => sync.syncNeedsSignIn());
    expect(sync.syncStatus()).toMatchObject({ kind: "error", message: "Sign in to the hub again to keep syncing." });
    const n = env.hub.log.length;
    await pass(300_000);
    expect(env.hub.log.length).toBe(n);
    const rev = boot.readSyncState()!.rev;
    env.hub.issue("tA2", "7");
    env.token = "tA2";
    env.onChange?.({ payload: { session: { ...session("7") } } });
    await until(() => sync.syncStatus().kind === "ok");
    expect(env.hub.log[n].path).toBe(`/app/v1/sync?since=${rev}`);
    expect(sync.firstSyncAsk()).toBeNull();
    expect(env.hub.value("7", "ot:theme")).toBe('"dark"');
  });

  // REQ-ASYNC-014: a full account is tried again no faster than once a minute
  it("waits a minute after a full account's 413", async () => {
    await start();
    await join();
    env.hub.force("POST", 413, "This account's synced copy is full. Remove saved items to sync more.");
    kv.setItem("ot:theme", '"dark"');
    await pass(3100);
    await until(() => sync.syncStatus().kind === "error");
    const n = posts().length;
    kv.setItem("ot:theme", '"light"');
    await pass(50_000);
    expect(posts().length).toBe(n);
    await pass(75_000);
    await until(() => env.hub.value("7", "ot:theme") === '"light"', "the write after a minute");
  });
});
