import { describe, expect, it, vi } from "vitest";

// Community links are read in a build with community on (VITE_COMMUNITY_ENABLED=1); off is the last case.
vi.hoisted(() => vi.stubEnv("VITE_COMMUNITY_ENABLED", "1"));

import { linkedPost, openedLink, postOfLink } from "../deep-link";

describe("opentrader:// links", () => {
  it("reads a post's link", () => {
    expect(linkedPost("opentrader://post/tkjs1al6fa")).toBe("tkjs1al6fa");
    expect(linkedPost("opentrader://post/TKJS1AL6FA/")).toBe("tkjs1al6fa");
    expect(linkedPost("opentrader://p/tkjs1al6fa?from=web")).toBe("tkjs1al6fa");
  });
  it("ignores anything else", () => {
    for (const u of ["https://community.opentrader.markets/p/abc123", "opentrader://chart?symbol=NVDA", "opentrader://post/../x", "opentrader://post/"]) expect(linkedPost(u)).toBeNull();
  });
});

describe("links the main menu opens from the clipboard", () => {
  const site = "https://community.opentrader.markets";
  it("reads an app link or a post's page", () => {
    expect(postOfLink("opentrader://post/tkjs1al6fa", site)).toBe("tkjs1al6fa");
    expect(postOfLink(" https://community.opentrader.markets/p/TKJS1AL6FA/?x=1 ", site)).toBe("tkjs1al6fa");
  });
  it("ignores anything else", () => {
    for (const u of ["", "hello", "https://community.opentrader.markets/", "https://community.opentrader.markets/p/", "https://example.com/p/abc123", "https://community.opentrader.markets/p/abc123/extra"])
      expect(postOfLink(u, site)).toBeNull();
  });
});

describe("links the app opens (#350)", () => {
  it("tells a post from a chart", () => {
    expect(openedLink("opentrader://post/tkjs1al6fa")).toEqual({ post: "tkjs1al6fa" });
    expect(openedLink("opentrader://chart?symbol=ARRY&interval=60")).toEqual({ chart: { symbol: "ARRY", interval: "60" } });
    expect(openedLink("https://demo.opentrader.markets/chart/?symbol=ARRY")).toEqual({ chart: { symbol: "ARRY" } });
    expect(openedLink("hello")).toBeNull();
  });
});

describe("links the app opens with community off (REQ-UPS-015)", () => {
  it("opens no post, charts still", async () => {
    vi.resetModules();
    vi.stubEnv("VITE_COMMUNITY_ENABLED", undefined);
    const off = await import("../deep-link");
    expect(off.openedLink("opentrader://post/tkjs1al6fa")).toBeNull();
    expect(off.postOfLink("https://community.opentrader.markets/p/tkjs1al6fa", "https://community.opentrader.markets")).toBeNull();
    expect(off.openedLink("opentrader://chart?symbol=ARRY")).toEqual({ chart: { symbol: "ARRY" } });
    vi.unstubAllEnvs();
  });
});
