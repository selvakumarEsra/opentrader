import { afterEach, describe, expect, it, vi } from "vitest";

/*
 * The Community website served by the hub under `/community` (specs/hub-community.md REQ-COMC-004, -009, -010, -016):
 * its addresses, the portal sign-in it uses, and the Copy link it writes. The build's base is `/community/`.
 */
vi.hoisted(() => {
  vi.stubEnv("BASE_URL", "/community/");
  vi.stubEnv("MODE", "community");
});
vi.mock("../../bindings", () => ({ commands: {} }));
vi.mock("../../data/hub/session", () => ({}));

const site = { origin: "https://hub.example", pathname: "/community/", search: "", hash: "" };
afterEach(() => {
  vi.unstubAllGlobals();
  vi.stubGlobal("location", site);
  vi.stubGlobal("window", globalThis);
  vi.stubGlobal("history", { pushState: () => {}, replaceState: () => {} });
  vi.stubGlobal("addEventListener", () => {});
});
vi.stubGlobal("location", site);
vi.stubGlobal("history", { pushState: () => {}, replaceState: () => {} });
vi.stubGlobal("addEventListener", () => {});
vi.stubGlobal("window", globalThis);

describe("the site's addresses under the hub's community base (REQ-COMC-004.A1, A3)", () => {
  it("reads a page's address without the base, and writes every link with it", async () => {
    const { parseRoute, siteHref, sitePath } = await import("../router");
    expect(siteHref("/t/NSE:RELIANCE")).toBe("/community/t/NSE:RELIANCE");
    expect(sitePath("/community")).toBe("/");
    expect(sitePath("/community/backtests")).toBe("/backtests");
    expect(sitePath("/api/x")).toBeNull();
    expect(parseRoute("/community/t/NSE:RELIANCE", "")).toEqual({ page: "ticker", ticker: "NSE:RELIANCE" });
    expect(parseRoute("/community/announcements", "")).toEqual({ page: "announcements" });
    expect(parseRoute("/community/backtests", "")).toEqual({ page: "backtests" });
    expect(parseRoute("/community/p/abc123/edit", "")).toEqual({ page: "edit", id: "abc123" });
    expect(parseRoute("/dashboard", "")).toEqual({ page: "notfound" });
  });

  // REQ-COMC-008.A3: the hub serves no contact page; the site has none either
  it("has no contact page", async () => {
    const { parseRoute } = await import("../router");
    expect(parseRoute("/community/contact", "")).toEqual({ page: "notfound" });
  });

  it("a ticker's address keeps its exchange", async () => {
    const { communityPrefix } = await import("../../community-shared/post-path");
    expect(communityPrefix("t:NSE:RELIANCE")).toBe("/t/NSE:RELIANCE");
  });
});

describe("signing in on the website with the portal's cookie (REQ-COMC-004.A2)", () => {
  it("goes to the portal's sign-in page, coming back to the page it was on", async () => {
    vi.stubGlobal("location", { origin: "https://hub.example", pathname: "/community/t/NSE:RELIANCE", search: "", hash: "" });
    const { portalSignInUrl } = await import("../../data/community/session");
    // the hub's /login door: signed out → /sign-in?next=…, then a full load of the path
    expect(portalSignInUrl()).toBe("https://hub.example/login?next=%2Fcommunity%2Ft%2FNSE%3ARELIANCE");
    expect(portalSignInUrl("/community/t/NSE:TCS?sort=new")).toBe("https://hub.example/login?next=%2Fcommunity%2Ft%2FNSE%3ATCS%3Fsort%3Dnew");
    // a page outside the site goes back to its home
    expect(portalSignInUrl("/dashboard")).toBe("https://hub.example/login?next=%2Fcommunity%2F");
  });

  it("the sign-in button sends the browser to the hub's /login with the page it was on", async () => {
    const assigned: string[] = [];
    vi.stubGlobal("location", { origin: "https://hub.example", pathname: "/community/t/NSE:RELIANCE", search: "", hash: "", assign: (u: string) => assigned.push(u) });
    const { signIn } = await import("../../data/community/session");
    await signIn();
    expect(assigned).toEqual(["https://hub.example/login?next=%2Fcommunity%2Ft%2FNSE%3ARELIANCE"]);
  });

  it("a 401 answer shows the sign-in prompt", async () => {
    vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ error: "Sign in.", code: "missing_token" }), { status: 401 }));
    const session = await import("../../data/community/session");
    await session.refreshMe();
    expect(session.access()).toBe("signed-out");
  });

  it("sends its calls with the cookie, and no Authorization header", async () => {
    vi.stubGlobal("location", { origin: "https://hub.example", pathname: "/community/", search: "", hash: "" });
    const calls: { url: string; init: RequestInit }[] = [];
    vi.stubGlobal("fetch", async (url: string, init: RequestInit = {}) => {
      calls.push({ url, init });
      return new Response(JSON.stringify({ posts: [], next_offset: null }), { status: 200, headers: { "content-type": "application/json" } });
    });
    const { api, COMMUNITY_URL, SITE } = await import("../../data/community/api");
    expect(SITE).toBe(true);
    expect(COMMUNITY_URL).toBe("https://hub.example/community");
    await api.feed("all", "new");
    expect(calls[0].url).toBe("https://hub.example/community/feed?scope=all&sort=new&offset=0");
    expect(calls[0].init.credentials).toBe("same-origin");
    expect(new Headers(calls[0].init.headers).has("authorization")).toBe(false);
  });

  it("a 403 answer means the account has no Community", async () => {
    vi.stubGlobal("location", { origin: "https://hub.example", pathname: "/community/", search: "", hash: "" });
    vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ error: "No community access.", code: "forbidden" }), { status: 403 }));
    const session = await import("../../data/community/session");
    await session.refreshMe();
    expect(session.access()).toBe("no-community");
  });
});

describe("live replies on the website (REQ-COMC-007)", () => {
  it("opens the hub's room on its own origin and sends no token", async () => {
    vi.stubGlobal("location", { origin: "https://hub.example", protocol: "https:", host: "hub.example", pathname: "/community/", search: "", hash: "" });
    const { liveRoom } = await import("../../data/community/api");
    expect(await liveRoom("abc123")).toEqual({ url: "wss://hub.example/community/posts/abc123/live", token: null });
  });
});

describe("Copy link (REQ-COMC-009.A2)", () => {
  it("copies the post's address on the hub, and a reply's with its place", async () => {
    const { postUrl } = await import("../../community-shared/post-path");
    const p = { id: "abc123", title: "Breakout on 1m", community: { id: "t:NSE:RELIANCE" } };
    expect(postUrl("https://hub.example/community", p)).toBe("https://hub.example/community/t/NSE:RELIANCE/comments/abc123/breakout_on_1m");
    expect(postUrl("https://hub.example/community/", { id: "abc123" }, "c9")).toBe("https://hub.example/community/p/abc123#comment-c9");
  });
});

describe("announcements (REQ-COMC-016.A2)", () => {
  it("only an admin gets the New announcement button", async () => {
    const { canAnnounce } = await import("../Announcements");
    expect(canAnnounce("admin")).toBe(true);
    expect(canAnnounce("member")).toBe(false);
    expect(canAnnounce(undefined)).toBe(false);
  });
});

describe("a member's profile (REQ-COMC-021.A1)", () => {
  it("a curve point without a result is drawn grey, not as a loss", async () => {
    const { curveDotColor } = await import("../ProfilePage");
    const { DOWN, FOG, UP } = await import("../ui");
    expect([curveDotColor(1.5), curveDotColor(-1), curveDotColor(null)]).toEqual([UP, DOWN, FOG]);
  });
});
