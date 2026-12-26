import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

// REQ-UPS-015: upstream's community is off unless the build sets VITE_COMMUNITY_ENABLED=1; off, a session token saved
// in the credential store by an earlier build is neither read nor sent.
const rust = vi.hoisted(() => ({ tokenReads: 0 }));
vi.mock("../../../bindings", () => ({
  commands: {
    communityTokenGet: async () => {
      rust.tokenReads++;
      return "saved-token";
    },
    communityTokenSet: async () => ({ status: "ok", data: null }),
  },
}));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: async () => undefined }));

const fetches: { url: string; auth: string | undefined }[] = [];

beforeEach(() => {
  vi.resetModules();
  rust.tokenReads = 0;
  fetches.length = 0;
  vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
    fetches.push({ url, auth: (init?.headers as Record<string, string> | undefined)?.authorization });
    return new Response(JSON.stringify({ user: { name: "someone" } }), { status: 200 });
  });
});

afterEach(() => {
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

describe("community in a build that does not set VITE_COMMUNITY_ENABLED", () => {
  it("is off when unset or 0", async () => {
    vi.stubEnv("VITE_COMMUNITY_ENABLED", undefined);
    expect((await import("../api")).COMMUNITY_ENABLED).toBe(false);
    vi.resetModules();
    vi.stubEnv("VITE_COMMUNITY_ENABLED", "0");
    expect((await import("../api")).COMMUNITY_ENABLED).toBe(false);
  });

  it("does not read nor send a saved session token, and calls no server", async () => {
    vi.stubEnv("VITE_COMMUNITY_ENABLED", undefined);
    const session = await import("../session");
    const { api, CommunityError } = await import("../api");
    await session.initSession();
    expect(session.ready()).toBe(true);
    expect(session.me()).toBeNull();
    expect(rust.tokenReads).toBe(0);
    await expect(api.me()).rejects.toBeInstanceOf(CommunityError);
    await expect(api.snapshotImage("x")).rejects.toBeInstanceOf(CommunityError);
    await expect(session.signIn("github")).rejects.toThrow();
    expect(fetches).toEqual([]);
  });
});

describe("community in a build with VITE_COMMUNITY_ENABLED=1", () => {
  it("is on and restores the saved session from the credential store", async () => {
    vi.stubEnv("VITE_COMMUNITY_ENABLED", "1");
    vi.stubEnv("VITE_COMMUNITY_URL", "https://hub.example/community");
    const session = await import("../session");
    expect((await import("../api")).COMMUNITY_ENABLED).toBe(true);
    await session.initSession();
    expect(rust.tokenReads).toBe(1);
    expect(fetches).toEqual([{ url: "https://hub.example/community/me", auth: "Bearer saved-token" }]);
  });
});
