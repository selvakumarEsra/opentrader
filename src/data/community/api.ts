/*
 * Community API client: the owner's market data hub serves the Community under `<hub origin>/community`
 * (specs/hub-community.md, COMC-DOC; the hub's specs/community.md, COM-DOC). Ticker communities (`t:NSE:RELIANCE`),
 * General, Backtests, Announcements and Suggestions; posts typed idea / analysis / question / post-mortem, ideas with
 * locked levels settled in R; backtests; replies; thumbs up or down; reports and moderation; and the website's views.
 *
 * Anonymous reads are off on the hub: nothing is sent without the member's access (REQ-COMC-001.A4).
 *   desktop          `VITE_COMMUNITY_URL` with the hub session's token as Bearer (REQ-COMC-002), one refresh on 401
 *   browser version  the web server's `/api/community/…`, which attaches the user's token (no token in the page)
 *   website          its own base on the hub origin, with the portal's session cookie (REQ-COMC-004)
 */


import type {
  Bar, Comment, Community, CommunityBan, Direction, EntryRule, HomeView, LogEntry, Me, Notice, Post, PostDetail, PostList,
  PostThread, PostType, Profile, ProfileReply, QueueItem, Ratings, Reason, ReplyKind, ReportReason, SearchView, SharedChart, Snapshot, Sort, SuggestionStatus,
  SuggestionsView, TickerRow, TickerView,
} from "../../community-shared/contract";


import { commands } from "../../bindings";

/** The browser version of the app (`--mode web`): its server forwards the community calls. */
const WEB_APP = import.meta.env.MODE === "web";
/** The Community website (`--mode community`), served by the hub under its community base. */
export const SITE = import.meta.env.MODE === "community";

/** The website's base path on the hub origin ("/community"), from the build's `base`. */
export const SITE_BASE = (import.meta.env.BASE_URL ?? "/").replace(/\/+$/, "");

/** The hub's community base, `<hub origin>/community` (REQ-COMC-001); "" when the build sets none. The website is
 *  served on it, so it is the website's own origin and base. */
export const COMMUNITY_URL = SITE && typeof location !== "undefined"
  ? `${location.origin}${SITE_BASE}`
  : ((import.meta.env.VITE_COMMUNITY_URL as string | undefined) ?? "").trim().replace(/\/+$/, "");

/** Where the requests go: the hub's base, or the browser version's own server. */
export const API_BASE = WEB_APP ? "/api/community" : COMMUNITY_URL;

/**
 * Community is on: the Community tab, share actions, notifications and the suggestions link. Off unless the build
 * sets VITE_COMMUNITY_ENABLED=1 and, for the desktop, the hub's community base (REQ-HSI-010); the website build is
 * the community itself. Off, no request is made. Private ideas work either way (REQ-COMC-006).
 */
export const COMMUNITY_ENABLED =
  SITE || (import.meta.env.VITE_COMMUNITY_ENABLED === "1" && (WEB_APP || COMMUNITY_URL !== ""));

/** The right rail's Community tab: the Community, or with it off the private ideas alone, which need no hub
 *  (REQ-COMC-006.A5). The browser version shows none while community is off (REQ-WEBB-019). */
export const COMMUNITY_TAB = COMMUNITY_ENABLED || (!WEB_APP && !SITE);

/** General: the posts about no one ticker. */
export const GENERAL = "c:general";
/** Members' feature suggestions (their own page on the website). */
export const SUGGESTIONS = "c:suggestions";
/** Strategy scripts backtested on many stocks, posted by the project (their own page on the website). */
export const BACKTESTS = "c:backtests";
/** The project's news: new features and releases (their own page on the website). */
export const ANNOUNCEMENTS = "c:announcements";

// The server's answers, typed once for the server and its clients.
export type * from "../../community-shared/contract";

/** A chart attached to a new post or reply: its state and picture (base64), or a snapshot sent from the app. */
export type ChartAttachment = { chart: SharedChart; image: string; imageType: string } | { snapshotId: string };

/** `ref_price`: the price now as the author states it, for a listing the hub does not price (idea-price.ts). */
export type NewIdea = { direction: Direction; entry: number; stop: number; target: number; expires: string; entry_rule: EntryRule; ref_price?: number };
export type NewPost = {
  type: PostType;
  title: string;
  body: string;
  idea?: NewIdea;
  linked_id?: string | null;
  attach?: ChartAttachment | null;
  /** "journal": trades shared from the trade journal (labelled self-reported). */
  origin?: "journal";
};

export type SearchFilters = { types: PostType[]; outcomes: string[]; posted: "week" | "90d" | "any"; minUseful: number };
export type SuggestionFilter = SuggestionStatus | "open" | "all";

export class CommunityError extends Error {
  /** `data`: the error answer's other fields (`code`, `new_issue_url`, `post_id`). */
  constructor(public status: number, message: string, public data: Record<string, unknown> = {}) {
    super(message);
  }
  /** The hub's machine code (`missing_token`, `insufficient_scope`, …). */
  get code(): string {
    return typeof this.data.code === "string" ? this.data.code : "";
  }
}

/** The error of a call made while community is off: nothing is sent. */
function communityOff(): CommunityError {
  return new CommunityError(0, "Community is off in this build.");
}

/** The error of a call made without the member's access: nothing is sent (REQ-COMC-001.A4). */
export function signedOutError(): CommunityError {
  return new CommunityError(401, "Sign in to the market data hub to use the Community.", { code: "missing_token" });
}

/** Called when the hub no longer takes the member's access (after the one refresh). */
let onUnauthorized: () => void = () => {};
export function setUnauthorizedHandler(fn: () => void): void {
  onUnauthorized = fn;
}

/** The hub origin of the community base. */
export function hubOrigin(): string {
  try {
    return new URL(COMMUNITY_URL).origin;
  } catch {
    return "";
  }
}

/** The desktop's `Authorization` value for the community's hub: the hub session's token (refreshed when due). */
async function authHeader(): Promise<string | null> {
  const origin = hubOrigin();
  if (!origin) return null;
  return commands.hubAuthHeader(origin).catch(() => null);
}

/** One refresh after a 401 (REQ-COMC-002.A3); null when the session ended. */
async function authRetry(used: string): Promise<string | null> {
  return commands.hubAuthRetry(hubOrigin(), used).catch(() => null);
}

/** A community call: `path` under the community base, with the member's access. Throws without sending when the
 *  desktop has no session for the community's hub. */
export async function send(path: string, init: RequestInit = {}): Promise<Response> {
  if (!COMMUNITY_ENABLED) throw communityOff();
  const url = API_BASE + path;
  if (SITE || WEB_APP) {
    // The portal's cookie (website) or the web server's session cookie (browser version): same origin, no token.
    return fetch(url, { ...init, credentials: "same-origin" });
  }
  const auth = await authHeader();
  if (!auth) throw signedOutError();
  const go = (a: string) => {
    const headers = new Headers(init.headers);
    headers.set("authorization", a);
    return fetch(url, { ...init, headers });
  };
  const first = await go(auth);
  if (first.status !== 401) return first;
  const again = await authRetry(auth);
  return again ? go(again) : first;
}

function unreachable(): CommunityError {
  // A failed fetch doesn't say why: only blame the connection when the system reports none.
  return new CommunityError(
    0,
    navigator.onLine ? "The community server is not responding. Try again later." : "Community is unreachable. Check your connection.",
  );
}

export async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
  const headers: Record<string, string> = {};
  if (body !== undefined) headers["content-type"] = "application/json";
  let res: Response;
  try {
    res = await send(path, { method, headers, body: body === undefined ? undefined : JSON.stringify(body) });
  } catch (e) {
    if (e instanceof CommunityError) {
      if (e.status === 401) onUnauthorized();
      throw e;
    }
    throw unreachable();
  }
  const data = await res.json().catch(() => ({}));
  if (!res.ok) {
    if (res.status === 401) onUnauthorized();
    throw new CommunityError(res.status, (data as { error?: string }).error ?? `Error ${res.status}`, data as Record<string, unknown>);
  }
  return data as T;
}

const enc = encodeURIComponent;

/** Full address of a picture or file path the server gives, under the community base (the browser version's
 *  server forwards it). The desktop loads it with `fetchImage`, not through this address. */
export function imageUrl(path: string): string {
  return /^https?:/.test(path) ? path : API_BASE + path;
}

/**
 * A picture for an <img>: on the desktop, fetched with the member's token and shown from memory (an object URL the
 * caller revokes); elsewhere the address itself, which the browser loads with its cookie. Null when it can't load.
 */
export async function fetchImage(path: string): Promise<{ src: string; revoke: () => void } | null> {
  if (SITE || WEB_APP) return { src: imageUrl(path), revoke: () => {} };
  if (/^https?:/.test(path) && !path.startsWith(COMMUNITY_URL + "/")) return null;
  const rel = /^https?:/.test(path) ? path.slice(COMMUNITY_URL.length) : path;
  try {
    const res = await send(rel);
    if (!res.ok) return null;
    const src = URL.createObjectURL(await res.blob());
    return { src, revoke: () => URL.revokeObjectURL(src) };
  } catch {
    return null;
  }
}

/**
 * A post's live room (REQ-COMC-007): its WebSocket address and the token of the first message, `{"type":"auth",…}`.
 * The browser version opens it on its own server, which signs in for the page; the website opens the hub's room on
 * its own origin, signed in at the handshake by the portal's cookie (no token, nothing sent). Null when no room is
 * opened: community off, or no session in the app.
 */
export async function liveRoom(postId: string): Promise<{ url: string; token: string | null } | null> {
  if (!COMMUNITY_ENABLED) return null;
  const path = `/posts/${enc(postId)}/live`;
  const ws = () => (location.protocol === "https:" ? "wss" : "ws");
  if (SITE) return { url: `${ws()}://${location.host}${SITE_BASE}${path}`, token: null };
  if (WEB_APP) return { url: `${ws()}://${location.host}${API_BASE}${path}`, token: null };
  const auth = await authHeader();
  if (!auth) return null;
  return { url: COMMUNITY_URL.replace(/^http/, "ws") + path, token: auth.replace(/^Bearer /, "") };
}

/** The hub closes a room with 4401 when its session ended or lacks `community:rw`. */
export const ROOM_SIGNED_OUT = 4401;

/** A room signed in by the cookie was refused (4401): the session is over, as after a 401 answer. */
export function roomSignedOut(): void {
  onUnauthorized();
}

/**
 * The community of a chart symbol (REQ-COMC-005): `EXCHANGE:SYMBOL` → `t:EXCHANGE:SYMBOL` in capitals, a space as
 * `_`. A symbol without an exchange (a bare ticker, an imported series, a formula, an economic series) has none.
 */
export function tickerCommunityId(symbol: string): string | null {
  const t = symbol.trim().toUpperCase().replace(/ /g, "_");
  return /^[A-Z]{2,10}:[A-Z0-9.\-&_]{1,30}$/.test(t) ? `t:${t}` : null;
}

/** The tickers of a watchlist the hub keeps for "my tickers" (`PUT /me/tickers`): those with a community. */
export function myTickers(symbols: string[]): string[] {
  return [...new Set(symbols.map((s) => tickerCommunityId(s)?.slice(2)).filter((t): t is string => !!t))];
}

const attachBody = (a?: ChartAttachment | null) =>
  !a ? {} : "snapshotId" in a ? { snapshot_id: a.snapshotId } : { chart: a.chart, image: a.image, image_type: a.imageType };

const qs = (o: Record<string, string | number | null | undefined>) =>
  Object.entries(o)
    .filter(([, v]) => v !== null && v !== undefined && v !== "")
    .map(([k, v]) => `${k}=${enc(String(v))}`)
    .join("&");

export const api = {
  /** A file of a backtest post: the per-stock table, a stock's bars and trades, the script. */
  backtestFile: <T>(postId: string, file: "stocks.json" | `s/${string}.json`, version?: number) =>
    request<T>("GET", `/backtests/${enc(postId)}/${file}${version ? `?v=${version}` : ""}`),
  me: () => request<Me>("GET", "/me"),
  updateMe: (fields: { name?: string; bio?: string }) => request<Me>("PATCH", "/me", fields),
  rename: (name: string) => request<Me>("PATCH", "/me", { name }),
  setTickers: (tickers: string[]) => request<Me>("PUT", "/me/tickers", { tickers }),
  snapshots: () => request<{ snapshots: Snapshot[] }>("GET", "/me/snapshots"),
  addSnapshot: (chart: SharedChart, image: string, imageType: string) => request<{ snapshot: Snapshot }>("POST", "/me/snapshots", { chart, image, image_type: imageType }),
  deleteSnapshot: (id: string) => request<{ ok: true }>("DELETE", `/me/snapshots/${enc(id)}`),
  /** A snapshot's picture (private: fetched with the session), as an object URL. */
  snapshotImage: async (id: string): Promise<string> => {
    const res = await send(`/me/snapshots/${enc(id)}/image`);
    if (!res.ok) throw new CommunityError(res.status, "The snapshot's picture is unavailable.");
    return URL.createObjectURL(await res.blob());
  },

  home: (sort: Sort, type: PostType | null) => request<HomeView>("GET", `/home?${qs({ sort, type })}`),
  ticker: (ticker: string) => request<TickerView>("GET", `/tickers/${enc(ticker)}`),
  tickerBars: (ticker: string) => request<{ bars: Bar[] }>("GET", `/tickers/${enc(ticker)}/bars`),
  tickers: () => request<{ mine: TickerRow[]; active: TickerRow[] }>("GET", "/tickers"),
  popularTickers: () => request<{ tickers: { id: string; title: string; post_count: number }[] }>("GET", "/tickers/popular"),
  search: (q: string, f: SearchFilters, offset = 0) =>
    request<SearchView>("GET", `/search?${qs({ q, type: f.types.join(","), outcome: f.outcomes.join(","), posted: f.posted, min_useful: f.minUseful || null, offset: offset || null })}`),
  profile: (name: string) => request<Profile>("GET", `/users/${enc(name)}`),
  userPosts: (name: string, type: PostType, offset = 0, limit = 8) =>
    request<PostList>("GET", `/users/${enc(name)}/posts?${qs({ type, offset, limit })}`),
  userReplies: (name: string, offset = 0) => request<{ replies: ProfileReply[]; next_offset: number | null }>("GET", `/users/${enc(name)}/replies?offset=${offset}`),
  watch: (name: string, on: boolean) => request<{ watching: boolean }>(on ? "POST" : "DELETE", `/users/${enc(name)}/watch`),

  community: (id: string) => request<{ community: Community }>("GET", `/communities/${enc(id)}`),
  follow: (id: string, on: boolean) => request<{ ok: true }>(on ? "POST" : "DELETE", `/communities/${enc(id)}/follow`),
  /** A notification for each new post in the community, or none. */
  bell: (id: string, on: boolean) => request<{ belled: boolean }>(on ? "POST" : "DELETE", `/communities/${enc(id)}/bell`),
  posts: (id: string, sort: Sort, offset = 0, type: PostType | null = null) =>
    request<PostList>("GET", `/communities/${enc(id)}/posts?${qs({ sort, offset, type })}`),
  feed: (scope: "following" | "all", sort: Sort, offset = 0, type: PostType | null = null) =>
    request<PostList>("GET", `/feed?${qs({ scope, sort, offset, type })}`),
  createPost: (id: string, p: NewPost) =>
    request<PostThread>("POST", `/communities/${enc(id)}/posts`, {
      type: p.type,
      title: p.title,
      body: p.body,
      idea: p.idea,
      linked_id: p.linked_id ?? undefined,
      origin: p.origin,
      ...attachBody(p.attach),
    }),

  /** supported: a suggestion the viewer supports. */
  post: (id: string) => request<PostDetail>("GET", `/posts/${enc(id)}`),
  /** The text, and the chart: "keep" it, "remove" it, or a new one. */
  editPost: (id: string, body: string, chart: ChartAttachment | "keep" | "remove" = "keep") =>
    request<PostThread>("PATCH", `/posts/${enc(id)}`, { body, ...(chart === "remove" ? { remove_chart: true } : chart === "keep" ? {} : attachBody(chart)) }),
  deletePost: (id: string) => request<{ ok: true }>("DELETE", `/posts/${enc(id)}`),
  rate: (id: string, reason: Reason, on: boolean) => request<{ useful_count: number; flag_count: number } & Ratings>("POST", `/posts/${enc(id)}/rate`, { reason, on }),
  markAnswer: (id: string, commentId: string | null) => request<{ answer_id: string | null }>("POST", `/posts/${enc(id)}/answer`, { comment_id: commentId }),
  comment: (postId: string, body: string, parentId: string | null, kind: ReplyKind | null = null, attach: ChartAttachment | null = null) =>
    request<{ comment: Comment }>("POST", `/posts/${enc(postId)}/comments`, { body, parent_id: parentId, kind, ...attachBody(attach) }),
  editComment: (id: string, body: string) => request<{ comment: Comment }>("PATCH", `/comments/${enc(id)}`, { body }),
  deleteComment: (id: string) => request<{ ok: true }>("DELETE", `/comments/${enc(id)}`),
  useful: (id: string, on: boolean, reason: "up" | "down" = "up") =>
    request<{ useful_count: number; flag_count: number; my_useful: boolean; my_down: boolean }>("POST", `/comments/${enc(id)}/useful`, { on, reason }),

  report: (type: "post" | "comment", id: string, reason: ReportReason, details: string) =>
    request<{ ok: true }>("POST", "/reports", { target_type: type, target_id: id, reason, details }),
  appeal: (type: "post" | "comment", id: string, details: string) => request<{ ok: true }>("POST", "/appeals", { target_type: type, target_id: id, details }),
  queue: () => request<{ items: QueueItem[] }>("GET", "/mod/queue"),
  unread: () => request<{ unread: number }>("GET", "/me/unread"),
  notifications: () => request<{ notifications: Notice[] }>("GET", "/me/notifications"),
  markRead: () => request<{ ok: true }>("POST", "/me/notifications/read"),
  communityLog: (id: string) => request<{ actions: LogEntry[] }>("GET", `/communities/${enc(id)}/log`),
  bans: (id: string) => request<{ bans: CommunityBan[] }>("GET", `/communities/${enc(id)}/bans`),
  communityBan: (id: string, name: string, ban: boolean, days = 0, reason = "") =>
    request<{ ok: true }>("POST", "/mod/community-ban", { community_id: id, name, ban, days, reason }),
  suggestions: (status: SuggestionFilter, sort: "top" | "new", q = "", offset = 0) =>
    request<SuggestionsView>("GET", `/suggestions?${qs({ status, sort, q, offset: offset || null })}`),
  suggest: (title: string, body: string) => request<{ post: Post }>("POST", "/suggestions", { title, body }),
  support: (id: string, on: boolean, why = "") => request<{ supporters: number; supported: boolean; comment: Comment | null }>("POST", `/suggestions/${enc(id)}/support`, { on, why }),
  setSuggestion: (id: string, fields: { status?: SuggestionStatus; note?: string; issue_number?: number | null }) =>
    request<{ post: Post }>("POST", `/mod/suggestions/${enc(id)}`, fields),
  /** A 501 error without a GitHub token on the server: its `new_issue_url` opens a prefilled issue. */
  promoteSuggestion: (id: string) => request<{ post: Post }>("POST", `/mod/suggestions/${enc(id)}/promote`),
  importIssue: (issue: number) => request<{ post: Post }>("POST", "/mod/suggestions/import", { issue }),
  modAction: (action: string, type: "post" | "comment" | "user", id: string, reason = "", days?: number) =>
    request<{ ok: true }>("POST", "/mod/action", { action, target_type: type, target_id: id, reason, days }),
};
