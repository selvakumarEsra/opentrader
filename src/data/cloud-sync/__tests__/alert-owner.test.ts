/*
 * An alert fires on the one computer that runs it (specs/account-sync.md REQ-ASYNC-013): the rules of another
 * computer of the synced account are not checked here, and a fire first reads the account (2 s at most) so a rule
 * moved to another computer just before does not fire on both.
 */
import { describe, expect, it, vi } from "vitest";

const env = vi.hoisted(() => {
  // The alert backend runs in the app shell.
  (globalThis as { window?: unknown }).window = {
    __TAURI_INTERNALS__: {},
    setInterval: (f: () => void, ms: number) => setInterval(f, ms),
    clearInterval: (t: ReturnType<typeof setInterval>) => clearInterval(t),
    setTimeout: (f: () => void, ms: number) => setTimeout(f, ms),
    clearTimeout: (t: ReturnType<typeof setTimeout>) => clearTimeout(t),
    addEventListener: () => {},
  };
  return { kv: new Map<string, string>(), fired: null as ((e: { payload: unknown }) => void) | null };
});

vi.mock("../../kv", () => ({
  getItem: (k: string) => env.kv.get(k) ?? null,
  setItem: (k: string, v: string) => void env.kv.set(k, v),
  removeItem: (k: string) => void env.kv.delete(k),
  onExternalChange: () => () => undefined,
}));
vi.mock("../../datafeed", () => ({ isFullSymbol: () => true, toFullSymbol: async (s: string) => s, onTradeTick: () => () => {} }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, fn: (e: { payload: unknown }) => void) => {
    if (name === "alert-fired") env.fired = fn;
    return () => {};
  }),
}));
vi.mock("../../../bindings", () => ({
  commands: new Proxy({ alertEngineInfo: async () => ({ previous: {} }) } as Record<string, unknown>, { get: (t, k: string) => t[k] ?? (async () => null) }),
  events: new Proxy({}, { get: () => ({ listen: async () => () => {} }) }),
}));

const rule = (id: string, device?: string) => ({
  id, symbol: "NSE:RELIANCE", resolution: "1D", left: { kind: "price" }, op: "crossing", right: { kind: "value", value: 2500 },
  frequency: "every_time", name: "", message: "", sound: "", popup: false, enabled: true, createdAt: 1, activeSince: 1, expiresAt: null,
  ...(device && { device }),
});

describe("an alert runs on one computer", () => {
  it("is checked only on the computer it runs on, and moved by Run on this computer", async () => {
    // This computer is A.
    env.kv.set("ot:sync:device", JSON.stringify({ id: "A", name: "Mac" }));
    env.kv.set("ot:alerts:v1", JSON.stringify([rule("mine", "A"), rule("theirs", "B"), rule("before-sync")]));
    const { alertStore, runsHere } = await import("../../alert-store");
    // REQ-ASYNC-013.A1, A4: B's rule is never checked here, whatever its condition does on A.
    expect(alertStore.enabledRules().map((r) => r.id)).toEqual(["mine", "before-sync"]);
    expect(runsHere(alertStore.rule("theirs")!)).toBe(false);
    // Alerts made before sync run on this computer once sync starts.
    alertStore.claimUnowned("A");
    expect(alertStore.rule("before-sync")!.device).toBe("A");
    alertStore.runHere("theirs");
    expect(alertStore.rule("theirs")!.device).toBe("A");
    expect(alertStore.enabledRules().map((r) => r.id)).toEqual(["mine", "theirs", "before-sync"]);
  });

  // REQ-ASYNC-013.A2, A3
  it("reads the account before firing: a rule moved to another computer fires there only", async () => {
    vi.resetModules();
    env.kv.set("ot:sync:device", JSON.stringify({ id: "A", name: "Mac" }));
    env.kv.set("ot:alerts:v1", JSON.stringify([rule("r1", "A")]));
    const { alertStore } = await import("../../alert-store");
    const device = await import("../device");
    const { startAlertBackend } = await import("../../alert-backend");
    const delivered: string[] = [];
    startAlertBackend((f) => delivered.push(f.rule.id), "main");
    await vi.waitFor(() => expect(env.fired).not.toBeNull());
    const fire = () => env.fired!({ payload: { window: "main", ruleId: "r1", price: 2501, time: 1, barTime: 1, offline: false } });
    // The rule as the store has it: owned by `owner`, which the read of the account may change.
    let owner = "A";
    vi.spyOn(alertStore, "rule").mockImplementation((id: string) => (id === "r1" ? ({ ...rule("r1", owner) } as never) : undefined));
    // The account says B took the rule over a moment ago: read before firing, it does not fire here.
    device.setAccountReader(async () => {
      owner = "B";
      return 1;
    });
    fire();
    await new Promise((r) => setTimeout(r, 20));
    expect(delivered).toEqual([]);
    // Still A's: it fires here; with the hub out of reach the read gives up after 2 s and the last known owner fires.
    owner = "A";
    vi.useFakeTimers();
    device.setAccountReader(() => new Promise(() => {}));
    fire();
    await vi.advanceTimersByTimeAsync(1900);
    expect(delivered).toEqual([]);
    await vi.advanceTimersByTimeAsync(200);
    expect(delivered).toEqual(["r1"]);
    vi.useRealTimers();
  });
});
