/*
 * Browser version: the live data of the Indian symbols the hub serves (specs/web-build.md REQ-WEBB-022, as the
 * desktop app's hub task, specs/hub-live-stream.md HLS-DOC and specs/india-hub-market.md REQ-INHUB-004). The web
 * server streams only the OpenTrader gateway's symbols and drops the Indian ones from a tab's subscriptions
 * (REQ-WEBB-020.A3), so this tab reads them from the hub itself, through the web server, with the signed-in user's
 * token (the page never holds one):
 *
 *   - with `stream:rt` granted: one WebSocket to the server's `/hub-stream/rt`, which authenticates at the hub; its
 *     trades, minute bars and quotes go to the views, a trade's change against the previous close of the latest
 *     snapshot; the snapshots are read once a minute beside it;
 *   - without it, once the hub refused it (`NOT_ENTITLED`, `downgraded`, close 4403), or while the stream is down:
 *     the hub's bulk snapshots (`/hub/market/v1/snapshot?tickers=`) every 5 seconds; when they cannot be read, each
 *     symbol's snapshot through the server (`get_ticker_snapshot`).
 *
 * The views get the same events the desktop app's backend sends (`trade-tick`, `chart-aggregate`, `chart-quote`,
 * `hub-live-tier`), so the watchlist's Last and Chg%, the chart's header quote, live bar and Bid / Ask lines work as
 * on desktop. A closed listing (`NSE:XYZ~20190315`) has no live data. The OpenTrader gateway token plays no part.
 */
import { emit } from "./tauri-event";
import { call, SERVER_BASE, signInAgain } from "./server";
import { isIndianSymbol } from "../data/india-symbols";

/** Snapshot polls without a stream. */
export const POLL_MS = 5000;
/** Snapshot polls beside a stream: the previous close of the trades' change. */
export const STREAM_POLL_MS = 60_000;
/** Snapshots of one bulk request at most (the hub's cap). */
const BATCH = 100;
/** Channels of the stream at most (under the hub's 500 per connection). */
const MAX_CHANNELS = 490;
/** Symbols read one by one through the server when the bulk snapshots cannot be read. */
const MAX_SINGLE = 50;
const RETRY_START_MS = 1000;
const RETRY_MAX_MS = 30_000;
/** Streams that closed before opening, in a row, before the tab keeps to polling. */
const FAILS_BEFORE_POLLING = 3;

type Tier = "connecting" | "realtime" | "polled";

/** The live symbols of the tab's subscriptions: its charts' (by pane) and its watchlist's (alerts included). */
const charts = new Map<string, string>();
let watch = new Set<string>();

/** The previous session's close per hub ticker, from the latest snapshot. */
const prevClose = new Map<string, number>();
/** Hub tickers the stream has sent a trade of: their snapshots no longer replace the stream's values. */
const streamed = new Set<string>();

let scopes: Promise<string[]> | null = null;
let socket: WebSocket | null = null;
let socketUp = false;
let subscribed: string[] = [];
/** The hub refused real-time to this session: polling until the page is loaded again. */
let refused = false;
let failedOpens = 0;
let retryMs = RETRY_START_MS;
let retryTimer: ReturnType<typeof setTimeout> | undefined;
let pollTimer: ReturnType<typeof setTimeout> | undefined;
let lastPoll = 0;
let tier: Tier = "polled";
/** A stream of this page came up once: a later reconnect shows the polled tier, not "connecting". */
let wasUp = false;

/** The hub's form of a symbol: upper case, `_` for a space (`NSE:NIFTY 50` → `NSE:NIFTY_50`). */
export function hubTicker(symbol: string): string {
  const [e, ...t] = symbol.trim().split(":");
  return `${e.trim().toUpperCase()}:${t.join(":").trim().toUpperCase().replace(/ /g, "_")}`;
}

/** An Indian listing with live data: not a closed listing of a reused symbol, nor a formula. */
export function isHubLive(symbol: string | null | undefined): symbol is string {
  return !!symbol && isIndianSymbol(symbol) && !symbol.includes("~") && !/[()*/+]/.test(symbol) && symbol.split(":").length === 2;
}

function allSymbols(): Set<string> {
  return new Set([...charts.values(), ...watch]);
}

function tickers(): string[] {
  return [...new Set([...allSymbols()].map(hubTicker))].sort();
}

/** The app's symbols of a hub ticker among `symbols`. */
function named(symbols: Iterable<string>, ticker: string): string[] {
  return [...symbols].filter((s) => hubTicker(s) === ticker.toUpperCase());
}

function setTier(next: Tier): void {
  if (next === tier) return;
  tier = next;
  void emit("hub-live-tier", { tier });
}

/** Notes a subscription command of the tab before it goes to the server (src/web/tauri-core.ts). */
export function noteSubscription(cmd: string, args: Record<string, unknown>): void {
  if (cmd === "set_chart_subscription") {
    const pane = String(args.pane);
    const symbol = typeof args.symbol === "string" ? args.symbol : null;
    if (isHubLive(symbol)) charts.set(pane, symbol);
    else charts.delete(pane);
  } else if (cmd === "set_watchlist_subscription") {
    const symbols = Array.isArray(args.symbols) ? args.symbols : [];
    watch = new Set(symbols.filter((s): s is string => typeof s === "string" && isHubLive(s)));
  } else {
    return;
  }
  update();
}

/** The session's scopes, read once (`/hub-auth/session`, no token in it). */
function sessionScopes(): Promise<string[]> {
  scopes ??= fetch(`${SERVER_BASE}/hub-auth/session`, { credentials: "same-origin", cache: "no-store" })
    .then((r) => (r.ok ? r.json() : {}))
    .then((v: { scopes?: unknown }) => (Array.isArray(v.scopes) ? v.scopes.map(String) : []))
    .catch(() => {
      scopes = null;
      return [];
    });
  return scopes;
}

function update(): void {
  const wanted = tickers();
  if (wanted.length === 0) {
    stopAll();
    return;
  }
  // Tickers not read yet: their values now, not at the next poll.
  if (wanted.some((t) => !prevClose.has(t) && !streamed.has(t))) schedulePoll(0);
  else if (pollTimer === undefined) schedulePoll(socketUp ? STREAM_POLL_MS : POLL_MS);
  void sessionScopes().then((s) => {
    if (tickers().length === 0) return;
    if (s.includes("stream:rt") && !refused) openStream();
    sendChannels();
  });
}

function stopAll(): void {
  clearTimeout(pollTimer);
  pollTimer = undefined;
  clearTimeout(retryTimer);
  retryTimer = undefined;
  const ws = socket;
  socket = null;
  socketUp = false;
  subscribed = [];
  ws?.close();
  streamed.clear();
  setTier("polled");
}

// ── Snapshots ──

type WireBar = { o?: number | null; h?: number | null; l?: number | null; c?: number | null; v?: number | null; t?: number | null };
type WireQuote = { t?: number | null; bid?: number | null; ask?: number | null; bidSize?: number | null; askSize?: number | null; bidExchange?: string | null; askExchange?: string | null };
export type WireSnapshot = {
  ticker: string;
  updated?: number | null;
  change?: number | null;
  changePct?: number | null;
  day?: WireBar | null;
  prev?: WireBar | null;
  minute?: WireBar | null;
  quote?: WireQuote | null;
};

function schedulePoll(ms: number): void {
  clearTimeout(pollTimer);
  pollTimer = setTimeout(() => void poll(), ms);
}

/** One poll of every ticker's snapshot, then the next. */
async function poll(): Promise<void> {
  pollTimer = undefined;
  const wanted = tickers();
  if (wanted.length === 0) return;
  lastPoll = Date.now();
  for (let i = 0; i < wanted.length; i += BATCH) {
    const chunk = wanted.slice(i, i + BATCH);
    const snaps = await bulkSnapshots(chunk);
    if (snaps) snaps.forEach(takeSnapshot);
    else await singleSnapshots(chunk.slice(0, MAX_SINGLE));
  }
  if (tickers().length === 0) return;
  const hidden = typeof document !== "undefined" && document.hidden;
  if (pollTimer === undefined) schedulePoll(socketUp || hidden ? STREAM_POLL_MS : POLL_MS);
}

/** The hub's bulk snapshots, with the user's token attached by the server; null when they cannot be read. */
async function bulkSnapshots(chunk: string[]): Promise<WireSnapshot[] | null> {
  try {
    const r = await fetch(`${SERVER_BASE}/hub/market/v1/snapshot?tickers=${encodeURIComponent(chunk.join(","))}`, {
      credentials: "same-origin",
      cache: "no-store",
    });
    if (r.status === 401) {
      signInAgain();
      return null;
    }
    if (!r.ok) return null;
    const body = (await r.json()) as { tickers?: WireSnapshot[] };
    return Array.isArray(body.tickers) ? body.tickers : [];
  } catch {
    return null;
  }
}

type Snapshot = { last: number; change: number; changePercent: number; dayHigh: number; dayLow: number; dayVolume: number };

/** Each symbol's snapshot through the server's own hub route (REQ-WEBB-004): the last price and change only. */
async function singleSnapshots(chunk: string[]): Promise<void> {
  await Promise.all(
    chunk.map(async (t) => {
      try {
        const s = (await call("get_ticker_snapshot", { symbol: t })) as Snapshot;
        takeSnapshot({ ticker: t, change: s.change, changePct: s.changePercent, day: { c: s.last, h: s.dayHigh, l: s.dayLow, v: s.dayVolume } });
      } catch {
        /* the next poll tries again */
      }
    }),
  );
}

const positive = (v: number | null | undefined): number | null => (typeof v === "number" && Number.isFinite(v) && v > 0 ? v : null);

/** A snapshot into the views (as the desktop's `emit_snapshot`): the day's numbers, or the previous session's before
 *  the day's first bar; its newest minute bar for the charts; its quote for the charts' Bid and Ask. */
export function takeSnapshot(w: WireSnapshot): void {
  const ticker = String(w.ticker ?? "").toUpperCase();
  if (!ticker) return;
  const prev = positive(w.prev?.c);
  if (prev !== null) prevClose.set(ticker, prev);
  if (streamed.has(ticker)) return;
  const day = positive(w.day?.c) !== null ? w.day! : (w.prev ?? {});
  const last = positive(day.c);
  const m = w.minute && positive(w.minute.c) !== null && typeof w.minute.t === "number" ? w.minute : null;
  const minute = m
    ? { time: Math.floor(m.t! / 1000), open: positive(m.o) ?? m.c!, high: positive(m.h) ?? m.c!, low: positive(m.l) ?? m.c!, close: m.c!, volume: m.v ?? 0 }
    : null;
  if (last !== null) {
    for (const symbol of named(allSymbols(), ticker)) {
      void emit("trade-tick", {
        symbol,
        price: last,
        change: w.change ?? 0,
        changePercent: w.changePct ?? 0,
        extChangePercent: null,
        volume: day.v ?? 0,
        source: "live",
        tradePrice: minute?.close ?? null,
        tradeTime: minute?.time ?? null,
        tradeHigh: minute?.high ?? null,
        tradeLow: minute?.low ?? null,
        dayHigh: day.h ?? 0,
        dayLow: day.l ?? 0,
      });
    }
  }
  if (minute) for (const symbol of named(charts.values(), ticker)) void emit("chart-aggregate", { symbol, ...minute, day: null });
  if (w.quote !== undefined) for (const symbol of named(charts.values(), ticker)) void emit("chart-quote", quoteOf(symbol, w.quote));
}

/** The hub's quote is all of the symbol's bid and ask: an empty side goes as 0, which clears that side only
 *  (REQ-INHUB-008). */
function quoteOf(symbol: string, q: WireQuote | null | undefined) {
  return {
    symbol,
    time: q?.t ?? 0,
    bid: positive(q?.bid) ?? 0,
    ask: positive(q?.ask) ?? 0,
    bidSize: q?.bidSize ?? null,
    askSize: q?.askSize ?? null,
    bidExchange: q?.bidExchange ?? null,
    askExchange: q?.askExchange ?? null,
  };
}

// ── The real-time stream (stream:rt) ──

/** A chart's `bar1m`, `trade` and `quote`, a watchlist's `trade`, at most MAX_CHANNELS (as the desktop's). */
export function channelsOf(chartSymbols: Iterable<string>, watchSymbols: Iterable<string>): string[] {
  const sorted = (xs: Iterable<string>) => [...new Set([...xs].map(hubTicker))].sort();
  const out: string[] = [];
  const add = (c: string) => {
    if (out.length < MAX_CHANNELS && !out.includes(c)) out.push(c);
  };
  for (const t of sorted(chartSymbols)) for (const kind of ["bar1m", "trade", "quote"]) add(`${kind}:${t}`);
  for (const t of sorted(watchSymbols)) add(`trade:${t}`);
  return out;
}

function streamUrl(): string {
  const origin = SERVER_BASE || location.origin;
  return `${origin.replace(/^http/, "ws")}/hub-stream/rt`;
}

function openStream(): void {
  if (socket || refused || retryTimer !== undefined) return;
  if (!wasUp) setTier("connecting");
  const ws = new WebSocket(streamUrl());
  socket = ws;
  let opened = false;
  ws.onopen = () => {
    opened = true;
    failedOpens = 0;
    subscribed = [];
    sendChannels();
  };
  ws.onmessage = (m) => {
    if (socket === ws) onFrame(String(m.data));
  };
  ws.onclose = (e: { code?: number; reason?: string }) => {
    if (socket !== ws) return;
    socket = null;
    socketUp = false;
    subscribed = [];
    streamed.clear();
    setTier("polled");
    const code = e?.code ?? 0;
    if (code === 4403 || /NOT_ENTITLED/.test(e?.reason ?? "") || (!opened && ++failedOpens >= FAILS_BEFORE_POLLING)) refused = true;
    if (code === 4401) signInAgain();
    // Polled meanwhile; the stream again after a wait, unless the hub refused it.
    if (tickers().length > 0) schedulePoll(0);
    if (refused || code === 4401 || tickers().length === 0) return;
    const wait = retryMs;
    retryMs = Math.min(retryMs * 2, RETRY_MAX_MS);
    retryTimer = setTimeout(() => {
      retryTimer = undefined;
      if (tickers().length > 0) openStream();
    }, wait);
  };
}

function sendChannels(): void {
  const ws = socket;
  if (!ws || ws.readyState !== 1) return;
  const next = channelsOf(charts.values(), watch);
  const drops = subscribed.filter((c) => !next.includes(c));
  const adds = next.filter((c) => !subscribed.includes(c));
  if (drops.length) ws.send(JSON.stringify({ op: "unsubscribe", channels: drops }));
  if (adds.length) ws.send(JSON.stringify({ op: "subscribe", channels: adds }));
  subscribed = next;
}

type Message = Record<string, unknown> & { type?: string; ticker?: string };

function onFrame(text: string): void {
  let msgs: Message[];
  try {
    const v = JSON.parse(text) as Message | Message[];
    msgs = Array.isArray(v) ? v : [v];
  } catch {
    return;
  }
  for (const m of msgs) onMessage(m);
}

const num = (v: unknown): number | null => (typeof v === "number" && Number.isFinite(v) ? v : null);

function onMessage(m: Message): void {
  const ticker = typeof m.ticker === "string" ? m.ticker.toUpperCase() : "";
  switch (m.type) {
    case "status":
      if (m.status === "authenticated") {
        socketUp = true;
        wasUp = true;
        retryMs = RETRY_START_MS;
        setTier("realtime");
        // Beside a stream the snapshots are read once a minute.
        if (pollTimer !== undefined && Date.now() - lastPoll < STREAM_POLL_MS) schedulePoll(STREAM_POLL_MS - (Date.now() - lastPoll));
      } else if (m.status === "downgraded") {
        endStream();
      }
      return;
    case "error":
      if (m.code === "NOT_ENTITLED" && (m.channel == null || m.channel === "-")) endStream();
      return;
    case "trade": {
      const price = num(m.p);
      if (!ticker || price === null || price <= 0) return;
      streamed.add(ticker);
      const prev = prevClose.get(ticker);
      const change = prev ? price - prev : null;
      const t = num(m.t);
      for (const symbol of named(allSymbols(), ticker)) {
        void emit("trade-tick", {
          symbol,
          price,
          change,
          changePercent: prev && change !== null ? (change / prev) * 100 : null,
          extChangePercent: null,
          volume: null,
          source: null,
          tradePrice: price,
          tradeTime: t === null ? null : Math.floor(t / 60_000) * 60,
          tradeHigh: null,
          tradeLow: null,
          dayHigh: null,
          dayLow: null,
        });
      }
      return;
    }
    case "bar": {
      if (m.tf !== "1m" || !ticker) return;
      const [t, o, h, l, c] = [num(m.t), num(m.o), num(m.h), num(m.l), num(m.c)];
      if (t === null || o === null || h === null || l === null || c === null) return;
      for (const symbol of named(charts.values(), ticker)) {
        void emit("chart-aggregate", { symbol, time: Math.floor(t / 1000), open: o, high: h, low: l, close: c, volume: num(m.v) ?? 0, day: null });
      }
      return;
    }
    case "quote":
      if (!ticker) return;
      for (const symbol of named(charts.values(), ticker)) void emit("chart-quote", quoteOf(symbol, m as WireQuote));
      return;
  }
}

/** The hub ended real-time for this session (`downgraded`, `NOT_ENTITLED`): polled from now on, no reconnect. */
function endStream(): void {
  refused = true;
  const ws = socket;
  ws?.close();
  if (socket === ws && ws) ws.onclose?.({ code: 4403 } as CloseEvent);
}

/** Tests only: forget everything. */
export function resetHubLive(): void {
  stopAll();
  charts.clear();
  watch = new Set();
  prevClose.clear();
  scopes = null;
  refused = false;
  failedOpens = 0;
  retryMs = RETRY_START_MS;
  lastPoll = 0;
  tier = "polled";
  wasUp = false;
}
