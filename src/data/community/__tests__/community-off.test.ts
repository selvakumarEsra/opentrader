import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

/*
 * The Community client against an in-test fake of the hub's community (specs/hub-community.md, COMC-DOC): the base
 * path, the hub session's token, the refresh on 401, the hub's error text, the ticker communities, and a build with
 * the Community off. `fetch` is the fake: it answers like the hub's module (webapp/internal/community) and records
 * what reaches it.
 */
const rust = vi.hoisted(() => ({
  header: "Bearer mdh_live_one" as string | null,
  retry: "Bearer mdh_live_two" as string | null,
  headerFor: [] as string[],
  retries: 0,
}));
vi.mock("../../../bindings", () => ({
  commands: {
    hubAuthHeader: async (address: string) => {
      rust.headerFor.push(address);
      return rust.header;
    },
    hubAuthRetry: async () => {
      rust.retries++;
      return rust.retry;
    },
  },
}));
const hub = vi.hoisted(() => ({ signedIn: true, scopes: ["rest:read", "community:rw"], signOuts: 0, signIns: 0 }));
vi.mock("../../hub/session", () => ({
  HUB_CANCELLED: "cancelled",
  hubSession: () => ({ signedIn: hub.signedIn, scopes: hub.scopes }),
  hasScope: (s: string) => hub.signedIn && hub.scopes.includes(s),
  initHubSession: async () => {},
  onHubSessionChange: () => () => {},
  isHubWeb: () => false,
  hubSignIn: async () => {
    hub.signIns++;
  },
  hubSignOut: async () => {
    hub.signOuts++;
    hub.signedIn = false;
  },
}));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: async () => undefined }));

type Seen = { url: string; method: string; auth: string | null; body: string | null };
const seen: Seen[] = [];
/** The fake hub: the access token it takes now, and its answers. */
let valid = "mdh_live_one";
let answer: (s: Seen) => Response = () => json({});
const json = (v: unknown, status = 200) => new Response(JSON.stringify(v), { status, headers: { "content-type": "application/json" } });

beforeEach(() => {
  vi.resetModules();
  seen.length = 0;
  rust.header = "Bearer mdh_live_one";
  rust.retry = "Bearer mdh_live_two";
  rust.headerFor.length = 0;
  rust.retries = 0;
  Object.assign(hub, { signedIn: true, scopes: ["rest:read", "community:rw"], signOuts: 0, signIns: 0 });
  valid = "mdh_live_one";
  answer = () => json({});
  vi.stubGlobal("fetch", async (url: string, init: RequestInit = {}) => {
    const h = new Headers(init.headers);
    const s = { url: String(url), method: init.method ?? "GET", auth: h.get("authorization"), body: (init.body as string) ?? null };
    seen.push(s);
    if (s.auth !== `Bearer ${valid}`) return json({ error: "This token has expired.", code: "token_expired" }, 401);
    return answer(s);
  });
  vi.stubGlobal("navigator", { onLine: true });
});

afterEach(() => {
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

const on = () => {
  vi.stubEnv("VITE_COMMUNITY_ENABLED", "1");
  vi.stubEnv("VITE_COMMUNITY_URL", "https://hub.example/community");
};

describe("a build with the Community off (REQ-HSI-010, REQ-COMC-006.A5)", () => {
  it("is off when unset or 0", async () => {
    vi.stubEnv("VITE_COMMUNITY_ENABLED", undefined);
    expect((await import("../api")).COMMUNITY_ENABLED).toBe(false);
    vi.resetModules();
    vi.stubEnv("VITE_COMMUNITY_ENABLED", "1");
    vi.stubEnv("VITE_COMMUNITY_URL", "");
    expect((await import("../api")).COMMUNITY_ENABLED).toBe(false);
    vi.resetModules();
    on();
    expect((await import("../api")).COMMUNITY_ENABLED).toBe(true);
  });

  it("does not read nor send a saved session token, and calls no server", async () => {
    vi.stubEnv("VITE_COMMUNITY_ENABLED", "0");
    const session = await import("../session");
    const { api, CommunityError, COMMUNITY_TAB } = await import("../api");
    await session.initSession();
    expect(session.ready()).toBe(true);
    expect(session.me()).toBeNull();
    await expect(api.me()).rejects.toBeInstanceOf(CommunityError);
    await expect(api.snapshotImage("x")).rejects.toBeInstanceOf(CommunityError);
    await expect(session.signIn()).rejects.toThrow();
    expect(COMMUNITY_TAB).toBe(true);
    expect(seen).toEqual([]);
    expect(rust.headerFor).toEqual([]);
  });
});

describe("a build with the Community on", () => {
  // REQ-UPS-015's case, now through the hub session: the session the app keeps (initHubSession) gives the member.
  it("is on and restores the saved session from the credential store", async () => {
    on();
    answer = (s) => (s.url.endsWith("/me") ? json({ user: { name: "Asha" }, moderates: [], follows: [] }) : json({}));
    const session = await import("../session");
    expect((await import("../api")).COMMUNITY_ENABLED).toBe(true);
    await session.initSession();
    expect(session.me()?.user.name).toBe("Asha");
    expect(seen[0].auth).toBe("Bearer mdh_live_one");
  });
});

describe("the hub's community base (REQ-COMC-001)", () => {
  // REQ-COMC-001.A1, A4
  it("sends the feed and a picture to <hub>/community with the member's token", async () => {
    on();
    const { api, fetchImage } = await import("../api");
    answer = (s) => (s.url.includes("/images/") ? new Response(new Blob(["png"]), { status: 200 }) : json({ posts: [], next_offset: null }));
    vi.stubGlobal("URL", Object.assign(URL, { createObjectURL: () => "blob:picture", revokeObjectURL: () => {} }));
    await api.feed("all", "new");
    const img = await fetchImage("/images/abc");
    expect(img?.src).toBe("blob:picture");
    expect(seen.map((s) => s.url)).toEqual(["https://hub.example/community/feed?scope=all&sort=new&offset=0", "https://hub.example/community/images/abc"]);
    expect(seen.every((s) => s.auth === "Bearer mdh_live_one")).toBe(true);
    expect(rust.headerFor[0]).toBe("https://hub.example");
  });

  // REQ-COMC-001.A4
  it("sends nothing without the member's token, and never to the hub origin's root", async () => {
    on();
    rust.header = null;
    const { api, fetchImage } = await import("../api");
    await expect(api.feed("all", "new")).rejects.toMatchObject({ status: 401 });
    expect(await fetchImage("/images/abc")).toBeNull();
    expect(seen).toEqual([]);
  });

  // REQ-COMC-001.A3
  it("the website link is the community base", async () => {
    on();
    expect((await import("../api")).COMMUNITY_URL).toBe("https://hub.example/community");
  });
});

describe("the hub session's member (REQ-COMC-002)", () => {
  // REQ-COMC-002.A1
  it("signed in with community:rw, the member is GET /me, with no second sign-in", async () => {
    on();
    answer = (s) => (s.url.endsWith("/me") ? json({ user: { name: "Ravi_Kumar" }, moderates: [], follows: [] }) : json({}));
    const session = await import("../session");
    await session.initSession();
    expect(session.access()).toBe("member");
    expect(session.me()?.user.name).toBe("Ravi_Kumar");
    expect(hub.signIns).toBe(0);
    expect(seen.map((s) => s.url)).toEqual(["https://hub.example/community/me"]);
  });

  // REQ-COMC-002.A2
  it("a session without the Community is told to ask the hub admin, and asks the hub nothing", async () => {
    on();
    hub.scopes = ["rest:read"];
    const session = await import("../session");
    await session.initSession();
    expect(session.access()).toBe("no-community");
    expect(session.me()).toBeNull();
    expect(seen).toEqual([]);
  });

  // REQ-COMC-002.A3
  it("an expired token is refreshed once and the request repeated", async () => {
    on();
    valid = "mdh_live_two";
    answer = () => json({ posts: [], next_offset: null });
    const { api } = await import("../api");
    await api.feed("all", "new");
    expect(seen.map((s) => s.auth)).toEqual(["Bearer mdh_live_one", "Bearer mdh_live_two"]);
    expect(rust.retries).toBe(1);
  });

  it("a failed refresh shows the member as signed out, with the hub's message", async () => {
    on();
    answer = (s) => (s.url.endsWith("/me") ? json({ user: { name: "Ravi_Kumar" }, moderates: [], follows: [] }) : json({}));
    const session = await import("../session");
    const { api } = await import("../api");
    await session.initSession();
    expect(session.me()).not.toBeNull();
    valid = "mdh_live_three";
    rust.retry = null;
    await expect(api.feed("all", "new")).rejects.toThrow("This token has expired.");
    expect(rust.retries).toBe(1);
    expect(session.me()).toBeNull();
  });

  // REQ-COMC-002.A4
  it("signing out in the Community signs the app out of the hub", async () => {
    on();
    const session = await import("../session");
    await session.signOut();
    expect(hub.signOuts).toBe(1);
    expect(session.access()).toBe("signed-out");
  });

  // REQ-COMC-003.A3: no bot check before a first post
  it("a first post is sent straight to POST /communities/{id}/posts", async () => {
    on();
    answer = () => json({ post: { id: "p1" } }, 201);
    const { api } = await import("../api");
    await api.createPost("c:general", { type: "analysis", title: "First post", body: "Hello" });
    expect(seen.map((s) => `${s.method} ${s.url}`)).toEqual(["POST https://hub.example/community/communities/c%3Ageneral/posts"]);
  });

  // REQ-COMC-003.A1: no routes behind the features the hub does not serve
  it("has no account deletion, e-mail alerts, contact, bot check, providers or moderator appointment", async () => {
    on();
    const { api } = await import("../api");
    for (const k of ["deleteAccount", "setMailAlerts", "contact", "messages", "checkStart", "providers", "setModerator", "moderators", "logout"])
      expect(api, k).not.toHaveProperty(k);
  });
});

describe("ticker communities (REQ-COMC-005)", () => {
  // REQ-COMC-005.A1
  it("maps EXCHANGE:SYMBOL to t:EXCHANGE:SYMBOL, and a symbol without an exchange to none", async () => {
    const { tickerCommunityId } = await import("../api");
    expect(tickerCommunityId("NSE:RELIANCE")).toBe("t:NSE:RELIANCE");
    expect(tickerCommunityId("nse:nifty 50")).toBe("t:NSE:NIFTY_50");
    expect(tickerCommunityId("nse:nifty_50")).toBe("t:NSE:NIFTY_50");
    expect(tickerCommunityId("NASDAQ:AAPL")).toBe("t:NASDAQ:AAPL");
    expect(tickerCommunityId("AAPL")).toBeNull();
    expect(tickerCommunityId("NSE:TCS/NSE:INFY")).toBeNull();
    expect(tickerCommunityId("(NSE:TCS+NSE:INFY)/2")).toBeNull();
  });

  // REQ-COMC-005.A3
  it("a watchlist's tickers are its listings with a community", async () => {
    on();
    answer = () => json({ user: {}, moderates: [], follows: [] });
    const { api, myTickers } = await import("../api");
    await api.setTickers(myTickers(["NSE:TCS", "NASDAQ:AAPL", "AAPL", "nse:tcs"]));
    expect(JSON.parse(seen[0].body!)).toEqual({ tickers: ["NSE:TCS", "NASDAQ:AAPL"] });
    expect(seen[0].method).toBe("PUT");
    expect(seen[0].url).toBe("https://hub.example/community/me/tickers");
  });

  // REQ-COMC-005.A2: the hub's refusal is shown as it says
  it("shows the hub's message when it refuses a ticker", async () => {
    on();
    answer = () => json({ error: "LSE is not an exchange this hub lists.", code: "bad_request" }, 400);
    const { api } = await import("../api");
    await expect(api.createPost("t:LSE:VOD", { type: "idea", title: "VOD", body: "" })).rejects.toMatchObject({
      status: 400,
      message: "LSE is not an exchange this hub lists.",
    });
  });
});

describe("ideas the hub does not price (REQ-COMC-020)", () => {
  // REQ-COMC-020.A1
  it("an idea on NASDAQ:AAPL carries the stated price as ref_price, and an idea on NSE none", async () => {
    on();
    answer = () => json({ post: { id: "p1", idea: { price_source: "client" } } }, 201);
    const { api } = await import("../api");
    const levels = { direction: "long" as const, entry: 200, stop: 190, target: 220, expires: "2027-02-01", entry_rule: "close" as const };
    await api.createPost("t:NASDAQ:AAPL", { type: "idea", title: "AAPL long", body: "", idea: { ...levels, ref_price: 198.5 } });
    await api.createPost("t:NSE:ABB", { type: "idea", title: "ABB long", body: "", idea: levels });
    expect(JSON.parse(seen[0].body!).idea.ref_price).toBe(198.5);
    expect(JSON.parse(seen[1].body!).idea).not.toHaveProperty("ref_price");
  });

  // REQ-COMC-020.A3
  it("the hub's 503 and 400 for an idea's price read plainly", async () => {
    on();
    const { api } = await import("../api");
    const { ideaErrorText } = await import("../../../community-shared/idea-price");
    answer = () => json({ error: "No price for $NASDAQ:AAPL right now, so the idea can't be tracked. Try again later.", code: "unavailable" }, 503);
    const e503 = await api.createPost("t:NASDAQ:AAPL", { type: "idea", title: "AAPL", body: "" }).catch((e) => e);
    expect(ideaErrorText(e503, "NASDAQ:AAPL")).toBe("No price for NASDAQ:AAPL right now, so the idea can't be tracked. Try again later.");
    answer = () => json({ error: "The price now (ref_price) is a number above 0 and at most 10000000.", code: "bad_request" }, 400);
    const e400 = await api.createPost("t:NASDAQ:AAPL", { type: "idea", title: "AAPL", body: "" }).catch((e) => e);
    expect(ideaErrorText(e400, "NASDAQ:AAPL")).toBe("The price now is a number above 0 and at most 10,000,000.");
    answer = () => json({ error: "Levels must be within 60% of the price now (100).", code: "bad_request" }, 400);
    const other = await api.createPost("t:NSE:ABB", { type: "idea", title: "ABB", body: "" }).catch((e) => e);
    expect(ideaErrorText(other, "NSE:ABB")).toBe("Levels must be within 60% of the price now (100).");
  });
});

describe("the posts' and replies' actions on the hub", () => {
  // REQ-COMC-009.A1
  it("a reply's thumb down sends its reason and takes the server's counts", async () => {
    on();
    answer = () => json({ useful_count: 2, flag_count: 1, my_useful: false, my_down: true });
    const { api } = await import("../api");
    const r = await api.useful("c1", true, "down");
    expect(JSON.parse(seen[0].body!)).toEqual({ on: true, reason: "down" });
    expect(r).toMatchObject({ useful_count: 2, flag_count: 1, my_down: true });
  });

  // REQ-COMC-012: the chart replaced with a snapshot, or removed
  it("edits a post's text and chart", async () => {
    on();
    answer = () => json({ post: { id: "p1" } });
    const { api } = await import("../api");
    await api.editPost("p1", "New text", { snapshotId: "s1" });
    await api.editPost("p1", "New text", "remove");
    await api.editPost("p1", "New text");
    expect(seen.map((s) => JSON.parse(s.body!))).toEqual([
      { body: "New text", snapshot_id: "s1" },
      { body: "New text", remove_chart: true },
      { body: "New text" },
    ]);
    expect(seen.every((s) => s.method === "PATCH" && s.url === "https://hub.example/community/posts/p1")).toBe(true);
  });

  // REQ-COMC-014.A1, A3
  it("rings a community's bell, and a refusal carries the hub's message", async () => {
    on();
    answer = () => json({ belled: true });
    const { api } = await import("../api");
    expect(await api.bell("t:NSE:RELIANCE", true)).toEqual({ belled: true });
    expect(`${seen[0].method} ${seen[0].url}`).toBe("POST https://hub.example/community/communities/t%3ANSE%3ARELIANCE/bell");
    answer = () => json({ error: "You are banned from posting.", code: "forbidden" }, 403);
    await expect(api.bell("t:NSE:RELIANCE", true)).rejects.toMatchObject({ status: 403, message: "You are banned from posting." });
  });

  // REQ-COMC-015.A2
  it("loads a stock of a backtest with the files' version", async () => {
    on();
    answer = () => json({ trades: [] });
    const { api } = await import("../api");
    await api.backtestFile("bt1", "s/NSE:RELIANCE.json", 1735000000);
    expect(seen[0].url).toBe("https://hub.example/community/backtests/bt1/s/NSE:RELIANCE.json?v=1735000000");
    answer = () => json({ error: "Not found.", code: "not_found" }, 404);
    await expect(api.backtestFile("bt1", "s/NSE:NONE.json", 1)).rejects.toMatchObject({ status: 404 });
  });

  // REQ-COMC-018.A2
  it("a Promote that the hub answers 501 carries the new issue's page", async () => {
    on();
    answer = () => json({ error: "No GitHub token.", code: "not_implemented", new_issue_url: "https://github.com/selvakumarEsra/opentrader/issues/new?title=x" }, 501);
    const { api, CommunityError } = await import("../api");
    const e = await api.promoteSuggestion("s1").catch((x) => x);
    expect(e).toBeInstanceOf(CommunityError);
    expect(e.data.new_issue_url).toBe("https://github.com/selvakumarEsra/opentrader/issues/new?title=x");
  });
});

describe("live rooms (REQ-COMC-007)", () => {
  // REQ-COMC-007.A2
  it("the desktop's room is the hub's, signed in with the session's token", async () => {
    on();
    const { liveRoom } = await import("../api");
    expect(await liveRoom("abc")).toEqual({ url: "wss://hub.example/community/posts/abc/live", token: "mdh_live_one" });
    rust.header = null;
    expect(await liveRoom("abc")).toBeNull();
  });

  it("the browser version's room is on its own server, which signs in", async () => {
    vi.stubEnv("MODE", "web");
    vi.stubEnv("VITE_COMMUNITY_ENABLED", "1");
    vi.stubGlobal("location", { protocol: "https:", host: "app.example", origin: "https://app.example" });
    const { liveRoom, API_BASE } = await import("../api");
    expect(API_BASE).toBe("/api/community");
    expect(await liveRoom("abc")).toEqual({ url: "wss://app.example/api/community/posts/abc/live", token: null });
  });

  // The server passes the hub's 4401 on: the browser version's room has no token, so the thread treats a 4401 close
  // as the end of the session (post-thread.test.ts); here, that end signs the member out so the sign-in prompt shows.
  it("the browser version's room refused with 4401 signs the member out", async () => {
    vi.stubEnv("MODE", "web");
    vi.stubEnv("VITE_COMMUNITY_ENABLED", "1");
    vi.stubGlobal("location", { protocol: "https:", host: "app.example", origin: "https://app.example" });
    vi.stubGlobal("fetch", async () => json({ user: { name: "Asha" }, moderates: [], follows: [] }));
    const session = await import("../session");
    const { liveRoom, roomSignedOut, ROOM_SIGNED_OUT } = await import("../api");
    await session.initSession();
    expect(session.me()?.user.name).toBe("Asha");
    expect((await liveRoom("abc"))?.token).toBeNull();
    expect(ROOM_SIGNED_OUT).toBe(4401);
    roomSignedOut();
    expect(session.me()).toBeNull();
  });

  // REQ-COMC-002.A5 in the page: no Authorization header, same-origin call
  it("the browser version's page sends its calls to /api/community with no token", async () => {
    vi.stubEnv("MODE", "web");
    vi.stubEnv("VITE_COMMUNITY_ENABLED", "1");
    valid = "";
    const calls: { url: string; auth: string | null; credentials?: string }[] = [];
    vi.stubGlobal("fetch", async (url: string, init: RequestInit = {}) => {
      calls.push({ url, auth: new Headers(init.headers).get("authorization"), credentials: init.credentials });
      return json({ posts: [], next_offset: null });
    });
    const { api } = await import("../api");
    await api.feed("all", "new");
    expect(calls).toEqual([{ url: "/api/community/feed?scope=all&sort=new&offset=0", auth: null, credentials: "same-origin" }]);
    expect(rust.headerFor).toEqual([]);
  });
});
