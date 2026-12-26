import { describe, expect, it, vi } from "vitest";
import releaseWorkflow from "../../../../.github/workflows/release.yml?raw";
import webWorkflow from "../../../../.github/workflows/web-image.yml?raw";
import { communityEnvProblem } from "../../../../scripts/check-community-env.mjs";

// specs/hub-sign-in.md REQ-HSI-010.A2: a release with community on must point it at the hub's `/community`.
describe("the community settings of a release build", () => {
  it("passes with community off", () => {
    expect(communityEnvProblem({})).toBeNull();
    expect(communityEnvProblem({ VITE_COMMUNITY_ENABLED: "0" })).toBeNull();
    expect(communityEnvProblem({ VITE_COMMUNITY_ENABLED: "0", VITE_COMMUNITY_URL: "https://community.opentrader.markets" })).toBeNull();
  });

  it("fails with community on and the address unset, upstream's, or not <hub>/community", () => {
    for (const url of [undefined, "", "https://community.opentrader.markets", "https://hub.opentrader.markets/community", "https://hub.example", "https://hub.example/communities", "http://hub.example/community"]) {
      expect(communityEnvProblem({ VITE_COMMUNITY_ENABLED: "1", VITE_COMMUNITY_URL: url }), String(url)).not.toBeNull();
    }
    expect(communityEnvProblem({ VITE_COMMUNITY_ENABLED: "1", VITE_COMMUNITY_URL: "https://hub.example/community" })).toBeNull();
    expect(communityEnvProblem({ VITE_COMMUNITY_ENABLED: "1", VITE_COMMUNITY_URL: "https://hub.example/community/" })).toBeNull();
  });

  it("is run by the desktop and the web release workflows before the frontend is built", () => {
    for (const [wf, build] of [[releaseWorkflow, "Build Tauri bundles"], [webWorkflow, "npm run build:web"]] as const) {
      const check = wf.indexOf("node scripts/check-community-env.mjs");
      expect(check).toBeGreaterThan(-1);
      expect(check).toBeLessThan(wf.indexOf(build));
    }
  });
});

// REQ-HSI-010.A1: built with VITE_COMMUNITY_ENABLED=0, community is off and nothing reaches its server.
describe("a build with community off", () => {
  it("hides the Community tab and sends no community request", async () => {
    vi.stubEnv("VITE_COMMUNITY_ENABLED", "0");
    vi.resetModules();
    const sent: string[] = [];
    vi.stubGlobal("fetch", async (url: string) => {
      sent.push(String(url));
      return new Response("{}");
    });
    const api = await import("../../community/api");
    expect(api.COMMUNITY_ENABLED).toBe(false);
    await expect(api.request("GET", "/me")).rejects.toThrow();
    expect(sent).toEqual([]);
    vi.unstubAllGlobals();
    vi.unstubAllEnvs();
  });
});
