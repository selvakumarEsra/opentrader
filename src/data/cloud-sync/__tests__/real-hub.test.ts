/*
 * Account sync against a running market data hub (specs/account-sync.md): run only when MDH_SYNC_E2E names one,
 * as `<portal address> <token A> <token B> <token without sync:rw>` (two sign-ins of one user: two computers). The
 * desktop app's Rust command `hub_sync_call` is stood in for by a plain HTTP call with the token.
 */
import { describe, expect, it, vi } from "vitest";

const E2E = ((globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env.MDH_SYNC_E2E ?? "").split(" ");
const [HUB, TA, TB, TN] = E2E;
const env = vi.hoisted(() => ({ token: "" }));

vi.mock("../../../bindings", () => ({
  commands: {
    hubSyncCall: async (address: string, method: string, path: string, body: string | null) => {
      try {
        const r = await fetch(address + path, {
          method,
          headers: { Authorization: `Bearer ${env.token}`, ...(body && { "Content-Type": "application/json" }) },
          body: body ?? undefined,
        });
        return { status: "ok", data: { status: r.status, body: await r.text(), retryAfter: r.headers.get("Retry-After") } };
      } catch {
        return { status: "error", error: "unreachable" };
      }
    },
  },
  events: {},
}));
vi.mock("../../hub/session", () => ({
  hubSession: () => ({ signedIn: true, address: HUB }),
  hubFetch: async () => {
    throw new Error("desktop only");
  },
  isHubWeb: () => false,
}));

function computer(initial: Record<string, string> = {}) {
  const data = new Map(Object.entries(initial));
  return {
    data,
    keys: () => [...data.keys()],
    get: (k: string) => data.get(k) ?? null,
    put: (k: string, v: string | null) => void (v === null ? data.delete(k) : data.set(k, v)),
  };
}

describe.skipIf(E2E.length < 4)("account sync with the real hub", () => {
  it("syncs two computers of one account, combines a change made on both, refuses no-sync tokens and stops when the copy is deleted", async () => {
    const { hubTransport, HubSyncError } = await import("../hub");
    const { firstSync, readCloud, SyncWiped } = await import("../engine");
    const as = (t: string) => <T>(f: () => Promise<T>) => {
      env.token = t;
      return f();
    };
    const A = as(TA);
    const B = as(TB);
    // A clean copy (a re-run against the same hub).
    await A(() => hubTransport.wipe());
    // REQ-ASYNC-001.A3: no sync:rw → NOT_ENTITLED.
    await expect(as(TN)(() => hubTransport.state())).rejects.toBeInstanceOf(HubSyncError);
    await expect(as(TN)(() => hubTransport.state())).rejects.toMatchObject({ kind: "not-entitled", status: 403 });

    // Computer A sends its watchlist settings and flags.
    const pcA = computer({ "ot:theme": '"dark"', "ot:symbol-flags": '{"NSE:TCS":"red"}', "ot:tabs:main": "[]" });
    const a = await A(async () => firstSync(pcA, hubTransport, "u", await readCloud(hubTransport), "local", () => {}).engine);
    await A(() => a.sync());
    // Computer B joins and takes the account's.
    const pcB = computer();
    const b = await B(async () => firstSync(pcB, hubTransport, "u", await readCloud(hubTransport), "cloud", () => {}).engine);
    await B(() => b.sync());
    expect(pcB.get("ot:theme")).toBe('"dark"');
    expect(pcB.get("ot:tabs:main")).toBeNull();
    // REQ-ASYNC-006.A1/A2: both change the flags before reading the other's; the second write is refused as behind,
    // read, combined and sent again.
    pcA.put("ot:symbol-flags", '{"NSE:TCS":"red","NSE:INFY":"blue"}');
    a.markDirty("ot:symbol-flags");
    pcB.put("ot:symbol-flags", '{"NSE:TCS":"red","NSE:SBIN":"green"}');
    b.markDirty("ot:symbol-flags");
    await A(() => a.sync());
    await B(() => b.sync());
    await A(() => a.sync());
    const both = { "NSE:TCS": "red", "NSE:INFY": "blue", "NSE:SBIN": "green" };
    expect(JSON.parse(pcA.get("ot:symbol-flags")!)).toEqual(both);
    expect(JSON.parse(pcB.get("ot:symbol-flags")!)).toEqual(both);
    // REQ-ASYNC-012: A deletes the copy; B's state check shows the new epoch, and its next read stops.
    const before = (await B(() => hubTransport.state())).epoch;
    await A(() => hubTransport.wipe());
    expect((await B(() => hubTransport.state())).epoch).toBe(before + 1);
    await expect(B(() => b.pull())).rejects.toBeInstanceOf(SyncWiped);
  });
});
