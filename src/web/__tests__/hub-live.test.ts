import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const emitted = vi.hoisted(() => [] as { event: string; payload: Record<string, unknown> }[]);
const calls = vi.hoisted(() => [] as { cmd: string; args: Record<string, unknown> }[]);
const signInAgain = vi.hoisted(() => vi.fn());
vi.mock("../tauri-event", () => ({ emit: async (event: string, payload: Record<string, unknown>) => void emitted.push({ event, payload }) }));
vi.mock("../server", () => ({
  SERVER_BASE: "",
  signInAgain,
  call: async (cmd: string, args: Record<string, unknown>) => {
    calls.push({ cmd, args });
    return { last: 2950, change: 10, changePercent: 0.34, dayHigh: 2960, dayLow: 2930, dayVolume: 1000 };
  },
}));

import { channelsOf, isHubLive, noteSubscription, POLL_MS, resetHubLive, STREAM_POLL_MS } from "../hub-live";

class FakeSocket {
  static all: FakeSocket[] = [];
  readyState = 0;
  sent: string[] = [];
  onopen?: () => void;
  onmessage?: (m: { data: string }) => void;
  onclose?: (e: { code?: number; reason?: string }) => void;
  constructor(readonly url: string) {
    FakeSocket.all.push(this);
  }
  send(t: string) {
    this.sent.push(t);
  }
  open() {
    this.readyState = 1;
    this.onopen?.();
  }
  frame(msgs: unknown[]) {
    this.onmessage?.({ data: JSON.stringify(msgs) });
  }
  close(code = 1000) {
    this.readyState = 3;
    this.onclose?.({ code });
  }
}

let scopes: string[] = [];
let snapshotStatus = 200;
const fetched: string[] = [];

const RELIANCE = {
  ticker: "NSE:RELIANCE",
  updated: 1798300000000,
  change: 10,
  changePct: 0.34,
  day: { o: 2940, h: 2960, l: 2930, c: 2950, v: 1000 },
  prev: { c: 2940 },
  minute: { t: 1798299960000, o: 2949, h: 2951, l: 2948, c: 2950, v: 20 },
  quote: { t: 1798299990000, bid: 2949.5, bidSize: 200, ask: 2950.5, askSize: 150 },
};

function fakeFetch(url: string) {
  fetched.push(url);
  if (url.startsWith("/hub-auth/session")) return Promise.resolve(new Response(JSON.stringify({ signedIn: true, scopes })));
  if (url.startsWith("/hub/market/v1/snapshot?tickers=")) {
    if (snapshotStatus !== 200) return Promise.resolve(new Response("{}", { status: snapshotStatus }));
    return Promise.resolve(new Response(JSON.stringify({ tickers: [RELIANCE] })));
  }
  return Promise.resolve(new Response("not here", { status: 404 }));
}

const ticks = () => emitted.filter((e) => e.event === "trade-tick").map((e) => e.payload);
const flush = () => vi.advanceTimersByTimeAsync(10);

describe("the browser version's live data of Indian symbols (REQ-WEBB-022)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    resetHubLive();
    emitted.length = 0;
    calls.length = 0;
    fetched.length = 0;
    FakeSocket.all = [];
    scopes = ["web"];
    snapshotStatus = 200;
    signInAgain.mockClear();
    vi.stubGlobal("fetch", vi.fn(fakeFetch));
    vi.stubGlobal("WebSocket", FakeSocket);
    vi.stubGlobal("location", { origin: "https://app.hub.example" });
  });
  afterEach(() => {
    resetHubLive();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  // REQ-WEBB-022.A1
  it("polls the hub's snapshots with no gateway token: the watchlist's Last and Chg% of an Indian symbol", async () => {
    noteSubscription("set_watchlist_subscription", { symbols: ["NASDAQ:AAPL", "NSE:RELIANCE", "NSE:XYZ~20190315"] });
    await flush();
    const asked = fetched.filter((u) => u.startsWith("/hub/market/"));
    expect(asked).toEqual(["/hub/market/v1/snapshot?tickers=NSE%3ARELIANCE"]);
    expect(ticks()).toEqual([expect.objectContaining({ symbol: "NSE:RELIANCE", price: 2950, change: 10, changePercent: 0.34, source: "live", dayHigh: 2960 })]);
    // No stream without stream:rt, no call to the server for it, and every 5 seconds again.
    expect(FakeSocket.all).toHaveLength(0);
    expect(calls).toHaveLength(0);
    await vi.advanceTimersByTimeAsync(POLL_MS);
    expect(fetched.filter((u) => u.startsWith("/hub/market/"))).toHaveLength(2);
  });

  // REQ-WEBB-022.A2
  it("gives a charted Indian symbol its header quote, live minute bar and Bid / Ask", async () => {
    noteSubscription("set_chart_subscription", { pane: "p1", symbol: "NSE:RELIANCE" });
    await flush();
    const events = emitted.map((e) => e.event);
    expect(events).toEqual(["trade-tick", "chart-aggregate", "chart-quote"]);
    expect(emitted[1].payload).toMatchObject({ symbol: "NSE:RELIANCE", time: 1798299960, close: 2950 });
    expect(emitted[2].payload).toMatchObject({ symbol: "NSE:RELIANCE", bid: 2949.5, ask: 2950.5 });
    // The pane moved to a US symbol: no more polls.
    noteSubscription("set_chart_subscription", { pane: "p1", symbol: "NASDAQ:AAPL" });
    const before = fetched.length;
    await vi.advanceTimersByTimeAsync(POLL_MS * 3);
    expect(fetched.length).toBe(before);
  });

  // REQ-WEBB-022.A3
  it("with stream:rt, streams through the server's /hub-stream/rt, a trade's change against the previous close", async () => {
    scopes = ["web", "stream:rt"];
    noteSubscription("set_chart_subscription", { pane: "p1", symbol: "NSE:RELIANCE" });
    noteSubscription("set_watchlist_subscription", { symbols: ["NSE:TCS"] });
    await flush();
    expect(FakeSocket.all).toHaveLength(1);
    const ws = FakeSocket.all[0];
    expect(ws.url).toBe("wss://app.hub.example/hub-stream/rt");
    ws.open();
    expect(ws.sent.map((t) => JSON.parse(t))).toEqual([
      { op: "subscribe", channels: ["bar1m:NSE:RELIANCE", "trade:NSE:RELIANCE", "quote:NSE:RELIANCE", "trade:NSE:TCS"] },
    ]);
    expect(ws.sent.join()).not.toContain("auth");
    ws.frame([{ type: "status", status: "authenticated" }]);
    expect(emitted.filter((e) => e.event === "hub-live-tier").map((e) => e.payload.tier)).toEqual(["connecting", "realtime"]);
    emitted.length = 0;
    ws.frame([{ type: "trade", ticker: "NSE:RELIANCE", p: 2961.4, t: 1798300005000 }, { type: "bar", tf: "1m", ticker: "NSE:RELIANCE", t: 1798299960000, o: 1, h: 2, l: 1, c: 2, v: 5 }]);
    const tick = ticks()[0];
    expect(tick).toMatchObject({ symbol: "NSE:RELIANCE", price: 2961.4, tradeTime: 1798299960 });
    expect(tick.change as number).toBeCloseTo(21.4);
    expect(tick.changePercent as number).toBeCloseTo((21.4 / 2940) * 100);
    expect(emitted.some((e) => e.event === "chart-aggregate")).toBe(true);
    // Beside a stream the snapshots are read once a minute, and do not replace a streamed symbol's values.
    const polls = () => fetched.filter((u) => u.startsWith("/hub/market/")).length;
    const n = polls();
    emitted.length = 0;
    await vi.advanceTimersByTimeAsync(POLL_MS * 2);
    expect(polls()).toBe(n);
    await vi.advanceTimersByTimeAsync(STREAM_POLL_MS);
    expect(polls()).toBe(n + 1);
    expect(ticks().some((t) => t.symbol === "NSE:RELIANCE")).toBe(false);
  });

  // REQ-WEBB-022.A4
  it("drops to polling for good when the hub downgrades the session", async () => {
    scopes = ["web", "stream:rt"];
    noteSubscription("set_watchlist_subscription", { symbols: ["NSE:RELIANCE"] });
    await flush();
    const ws = FakeSocket.all[0];
    ws.open();
    ws.frame([{ type: "status", status: "authenticated" }]);
    ws.frame([{ type: "status", status: "downgraded", reason: "revoked" }]);
    await flush();
    const n = fetched.filter((u) => u.startsWith("/hub/market/")).length;
    await vi.advanceTimersByTimeAsync(POLL_MS * 2 + 60_000);
    expect(fetched.filter((u) => u.startsWith("/hub/market/")).length).toBeGreaterThanOrEqual(n + 2);
    expect(FakeSocket.all).toHaveLength(1);
    expect(emitted.filter((e) => e.event === "hub-live-tier").slice(-1)[0]?.payload.tier).toBe("polled");
  });

  // REQ-WEBB-022.A1: the bulk route refused, each symbol's snapshot through the server.
  it("reads each symbol's snapshot through the server when the bulk snapshots cannot be read", async () => {
    snapshotStatus = 403;
    noteSubscription("set_watchlist_subscription", { symbols: ["NSE:RELIANCE"] });
    await flush();
    expect(calls).toEqual([{ cmd: "get_ticker_snapshot", args: { symbol: "NSE:RELIANCE" } }]);
    expect(ticks()[0]).toMatchObject({ symbol: "NSE:RELIANCE", price: 2950, change: 10 });
  });

  it("knows which symbols have live data from the hub", () => {
    expect(isHubLive("NSE:RELIANCE")).toBe(true);
    expect(isHubLive("NSE:NIFTY 50")).toBe(true);
    expect(isHubLive("NSE:XYZ~20190315")).toBe(false);
    expect(isHubLive("NASDAQ:AAPL")).toBe(false);
    expect(isHubLive("NSE:RELIANCE/NSE:TCS")).toBe(false);
    expect(channelsOf(["NSE:NIFTY 50"], ["NSE:NIFTY 50"])).toEqual(["bar1m:NSE:NIFTY_50", "trade:NSE:NIFTY_50", "quote:NSE:NIFTY_50"]);
  });
});
