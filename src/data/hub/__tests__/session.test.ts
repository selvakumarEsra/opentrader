import { beforeEach, describe, expect, it, vi } from "vitest";

// The desktop's Rust side as src-tauri/src/hub_session.rs behaves: one sign-in at a time, a second call ends the
// waiting one ("cancelled"); the session event reaches every window.
const rust = vi.hoisted(() => ({
  waiting: [] as { address: string; resolve: (v: unknown) => void }[],
  view: { signedIn: false, address: null, userId: null, email: null, name: null, scopes: [], persisted: true, message: null } as Record<string, unknown>,
  onChange: null as ((e: { payload: { session: unknown } }) => void) | null,
  header: null as string | null,
  retry: null as string | null,
  calls: [] as string[],
}));
const signedIn = (over: Record<string, unknown> = {}) => ({
  signedIn: true, address: "https://hub.example", userId: "7", email: "asha@example.com", name: "Asha", scopes: ["rest:read", "sync:rw"], persisted: true, message: null, ...over,
});

vi.mock("../../../bindings", () => ({
  commands: {
    hubSessionGet: async () => rust.view,
    hubSignIn: (address: string) =>
      new Promise((resolve) => {
        for (const w of rust.waiting.splice(0)) w.resolve({ status: "error", error: "cancelled" });
        rust.waiting.push({ address, resolve });
      }),
    hubSignInCancel: async () => {
      for (const w of rust.waiting.splice(0)) w.resolve({ status: "error", error: "cancelled" });
    },
    hubSignOut: async () => ({ ...rust.view, signedIn: false, email: null, name: null, scopes: [] }),
    hubAuthHeader: async (address: string) => {
      rust.calls.push(`header ${address}`);
      return rust.header;
    },
    hubAuthRetry: async (address: string, used: string) => {
      rust.calls.push(`retry ${address} ${used}`);
      return rust.retry;
    },
  },
  events: {
    hubSessionChanged: {
      listen: async (fn: (e: { payload: { session: unknown } }) => void) => {
        rust.onChange = fn;
        return () => {};
      },
    },
  },
}));
vi.mock("../../kv", () => ({ getItem: () => null, setItem: () => {}, removeItem: () => {}, onExternalChange: () => () => {} }));

import { setSettings } from "../../../window/header/app-settings/store";
import hubTabSource from "../../../window/header/app-settings/HubTab.tsx?raw";
import {
  cancelHubSignIn, hasScope, hubAccountView, hubAuthHeader, hubFetch, HubNotConfigured, hubSession, hubSignIn, hubSignOut, hubSigningIn, initHubSession, onHubSessionChange,
} from "../session";

/** The sign-in waits for the browser: what comes before is asynchronous, so wait for it rather than look once. */
const waiting = (n = 1) => vi.waitFor(() => expect(rust.waiting).toHaveLength(n));

describe("hub session (desktop)", () => {
  beforeEach(async () => {
    setSettings("hubAddress", "https://hub.example");
    rust.waiting.length = 0;
    rust.calls.length = 0;
    await initHubSession();
    rust.onChange?.({ payload: { session: { ...rust.view } } });
  });

  // specs/hub-sign-in.md REQ-HSI-003.A1, A2
  it("a second click starts the sign-in over and keeps the button busy until it ends", async () => {
    const first = hubSignIn();
    await waiting();
    expect(hubSigningIn()).toBe(true);
    const second = hubSignIn();
    await expect(first).rejects.toThrow("cancelled");
    await waiting();
    expect(hubSigningIn()).toBe(true);
    rust.waiting[0].resolve({ status: "ok", data: signedIn() });
    await second;
    expect(hubSigningIn()).toBe(false);
    expect(hubSession().email).toBe("asha@example.com");
  });

  // REQ-HSI-003.A3
  it("cancel frees the button at once", async () => {
    const p = hubSignIn();
    await waiting();
    cancelHubSignIn();
    expect(hubSigningIn()).toBe(false);
    await expect(p).rejects.toThrow("cancelled");
  });

  // REQ-HSI-006.A2; the change event (sign-in, account switch, sign-out in another window)
  it("follows the session across windows and tells what changed", async () => {
    const seen: string[] = [];
    const off = onHubSessionChange((c) => seen.push(c));
    rust.onChange!({ payload: { session: signedIn() } });
    expect(hasScope("rest:read")).toBe(true);
    expect(hasScope("sync:rw")).toBe(true);
    expect(hasScope("community:rw")).toBe(false);
    expect(hasScope("stream:rt")).toBe(false);
    rust.onChange!({ payload: { session: signedIn({ email: "ravi@example.com" }) } });
    rust.onChange!({ payload: { session: signedIn({ email: "ravi@example.com", scopes: ["rest:read"] }) } });
    await hubSignOut();
    expect(seen).toEqual(["signed-in", "account-switched", "updated", "signed-out"]);
    expect(hasScope("rest:read")).toBe(false);
    off();
  });

  // REQ-HSI-008: the header comes from Rust (session first, else the pasted token) for Settings' address
  it("asks Rust for the header of the hub address", async () => {
    rust.header = "Bearer mdh_live_session";
    expect(await hubAuthHeader()).toBe("Bearer mdh_live_session");
    expect(rust.calls).toEqual(["header https://hub.example"]);
    setSettings("hubAddress", "http://not-local.example");
    expect(await hubAuthHeader()).toBeNull();
  });

  // REQ-HSI-005.A3, REQ-HSI-008.A4
  it("retries a 401 once with the refreshed header, and never with another token", async () => {
    const sent: (string | null)[] = [];
    const fetchMock = vi.fn(async (_url: string, init: RequestInit) => {
      sent.push(new Headers(init.headers).get("Authorization"));
      return new Response("{}", { status: sent.length === 1 ? 401 : 200 });
    });
    vi.stubGlobal("fetch", fetchMock);
    rust.header = "Bearer old";
    rust.retry = "Bearer new";
    const r = await hubFetch("/market/v1/bars/NSE:RELIANCE");
    expect(r.status).toBe(200);
    expect(fetchMock.mock.calls[0][0]).toBe("https://hub.example/market/v1/bars/NSE:RELIANCE");
    expect(sent).toEqual(["Bearer old", "Bearer new"]);

    // the session ended: no retry header, the 401 goes back, nothing else is sent
    sent.length = 0;
    rust.retry = null;
    expect((await hubFetch("/market/v1/x")).status).toBe(401);
    expect(sent).toEqual(["Bearer old"]);

    rust.header = null;
    await expect(hubFetch("/market/v1/x")).rejects.toBeInstanceOf(HubNotConfigured);
    vi.unstubAllGlobals();
  });
});

describe("hub session (browser version)", () => {
  // REQ-HSI-004.A3, REQ-HSI-009.A2: the page holds no token and calls the hub through its server
  it("has no header and calls /hub on its own origin", async () => {
    vi.stubEnv("MODE", "web");
    const fetchMock = vi.fn(async () => new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);
    expect(await hubAuthHeader()).toBeNull();
    await hubFetch("/market/v1/bars/NSE:RELIANCE?tf=1d");
    const [url, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit];
    expect(url).toBe("/hub/market/v1/bars/NSE:RELIANCE?tf=1d");
    expect(new Headers(init.headers).get("Authorization")).toBeNull();
    expect(init.credentials).toBe("same-origin");
    vi.unstubAllGlobals();
    vi.unstubAllEnvs();
  });
});

describe("Settings > Market data hub, the account", () => {
  const out = { signedIn: false, address: null, userId: null, email: null, name: null, scopes: [], persisted: true, message: null };

  // REQ-HSI-001.A2
  it("asks for the address first", () => {
    expect(hubAccountView(out, false)).toEqual({ kind: "address-needed" });
    expect(hubAccountView(out, true)).toEqual({ kind: "signed-out", message: null });
  });

  // REQ-HSI-006.A2
  it("shows the account and which features were granted", () => {
    const v = hubAccountView(signedIn({ scopes: ["rest:read", "sync:rw"] }), true);
    expect(v.kind === "signed-in" && v.who).toBe("Asha (asha@example.com)");
    expect(v.kind === "signed-in" && v.features.map((f) => [f.label, f.granted])).toEqual([
      ["Market data", true], ["Sync", true], ["Community", false], ["Real-time", false],
    ]);
    expect(hubTabSource).toContain("ask your hub admin");
  });

  // REQ-HSI-004.A2, REQ-HSI-005.A4
  it("says when the session lasts only until the app closes, and why it ended", () => {
    const v = hubAccountView(signedIn({ persisted: false }), true);
    expect(v.kind === "signed-in" && v.untilClose).toBe(true);
    expect(hubTabSource).toContain("Signed in until the app closes");
    expect(hubAccountView({ ...out, message: "Your hub session ended. Sign in again." }, true)).toEqual({ kind: "signed-out", message: "Your hub session ended. Sign in again." });
  });

  // REQ-HSI-010.A3: hub sign-in does not depend on the community switch
  it("offers Sign in whatever VITE_COMMUNITY_ENABLED is", () => {
    expect(hubTabSource).not.toMatch(/COMMUNITY_ENABLED|data\/community/);
    expect(hubTabSource).toContain('data-name="hub-sign-in"');
  });
});
