/* The hub admin notice for real-time Indian data (specs/hub-live-stream.md REQ-HLS-006). */
import { beforeEach, describe, expect, it, vi } from "vitest";

const h = vi.hoisted(() => ({
  kv: new Map<string, string>(),
  session: { signedIn: true, address: "https://hub.example", scopes: ["rest:read"] as string[] },
  dialogs: [] as { title?: string; text: string; mainText?: string; cancelText?: string | null; onConfirm: () => void }[],
  opened: [] as string[],
}));

vi.mock("../../../data/kv", () => ({
  getItem: (k: string) => h.kv.get(k) ?? null,
  setItem: (k: string, v: string) => void h.kv.set(k, v),
}));
vi.mock("../../../data/hub/session", () => ({
  hubSession: () => h.session,
  hasScope: (s: string) => h.session.scopes.includes(s),
}));
vi.mock("../../../components/Dialogs", () => ({ showConfirm: (o: (typeof h.dialogs)[number]) => void h.dialogs.push(o) }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: async (u: string) => void h.opened.push(u) }));

import { maybeShowHubLiveNotice, noticeDue, NOTICE } from "../hub-live-notice";

const DAY = 24 * 3600 * 1000;
const T0 = Date.UTC(2026, 11, 26);

describe("the hub admin notice", () => {
  beforeEach(() => {
    h.kv.clear();
    h.dialogs.length = 0;
    h.opened.length = 0;
    h.session = { signedIn: true, address: "https://hub.example/", scopes: ["rest:read"] };
  });

  it("is shown the first time, and its action opens the hub portal, with no other request (A1)", async () => {
    const fetchSpy = vi.spyOn(globalThis, "fetch");
    maybeShowHubLiveNotice(T0);
    expect(h.dialogs).toHaveLength(1);
    expect(h.dialogs[0]).toMatchObject({ title: NOTICE.title, mainText: "Open the hub portal", cancelText: "Skip" });
    h.dialogs[0].onConfirm();
    await Promise.resolve();
    expect(h.opened).toEqual(["https://hub.example/"]);
    expect(fetchSpy).not.toHaveBeenCalled();
    fetchSpy.mockRestore();
  });

  it("names no price, plan or date (A2)", () => {
    for (const t of Object.values(NOTICE)) {
      expect(t).not.toMatch(/[$€£₹]|\d|USD|INR|month|year|plan|subscri|checkout|sign in/i);
    }
  });

  it("comes back once on day 7, never a third time (A3)", () => {
    maybeShowHubLiveNotice(T0);
    maybeShowHubLiveNotice(T0 + 6 * DAY);
    expect(h.dialogs).toHaveLength(1);
    maybeShowHubLiveNotice(T0 + 7 * DAY);
    expect(h.dialogs).toHaveLength(2);
    maybeShowHubLiveNotice(T0 + 30 * DAY);
    expect(h.dialogs).toHaveLength(2);
    expect(noticeDue({ firstAt: T0, reminded: true }, T0 + 99 * DAY, false)).toBeNull();
  });

  it("never shows with stream:rt, nor to a user not signed in to the hub (A4)", () => {
    h.session = { signedIn: true, address: "https://hub.example", scopes: ["rest:read", "stream:rt"] };
    maybeShowHubLiveNotice(T0);
    maybeShowHubLiveNotice(T0 + 8 * DAY);
    expect(h.dialogs).toHaveLength(0);
    expect(noticeDue({ firstAt: T0, reminded: false }, T0 + 8 * DAY, true)).toBeNull();
    h.session = { signedIn: false, address: null as unknown as string, scopes: [] };
    maybeShowHubLiveNotice(T0);
    expect(h.dialogs).toHaveLength(0);
  });
});
