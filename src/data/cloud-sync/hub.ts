/*
 * Account sync's exchange with the market data hub (specs/account-sync.md REQ-ASYNC-001): the hub's app API
 * `<hub>/app/v1/sync` (the hub's SYNC-DOC), with the hub sign-in's token.
 *
 * The desktop app calls it from Rust (`hub_sync_call`: the hub answers no page origin, and the token stays in Rust);
 * the browser version through its web server (`hubFetch`: `/hub/app/v1/sync`, the server attaches the token).
 *
 * A refusal becomes a `HubSyncError` the sync shows and acts on (REQ-ASYNC-014): 401 asks to sign in again, 403
 * `NOT_ENTITLED` stops until the next sign-in, 413 waits a minute, 429 waits for `Retry-After`, 5xx and a hub out of
 * reach wait for the next cycle. A write refused with 409 is `SyncBehind` (read and send again) or, with the copy's
 * new epoch only, `SyncWiped` (the copy was deleted).
 */
import { commands } from "../../bindings";
import { hubFetch, hubSession, isHubWeb } from "../hub/session";
import { SyncBehind, SyncWiped, type SyncRead, type SyncTransport, type SyncWrite } from "./engine";

/** What the sync does about a refusal. */
export type HubSyncFailure = "unauthorized" | "not-entitled" | "full" | "rate-limited" | "unavailable" | "unreachable" | "other";

/** The message when the hub cannot be reached at all (REQ-ASYNC-014.A3). */
export const UNREACHABLE = "The hub could not be reached. Sync tries again in a minute.";
/** The message when the sign-in has to be made again (REQ-ASYNC-014.A2). */
export const SIGN_IN_AGAIN = "Sign in to the hub again to keep syncing.";
/** The message when the account has no sync access (REQ-ASYNC-001.A3). */
export const NOT_ENTITLED = "This account has no sync access on the hub. Ask your hub admin.";

export class HubSyncError extends Error {
  constructor(
    readonly kind: HubSyncFailure,
    message: string,
    readonly status = 0,
    /** Seconds to wait before the next write, from `Retry-After` (429). */
    readonly retryAfter: number | null = null,
    readonly data: Record<string, unknown> = {},
  ) {
    super(message);
  }
}

type Answer = { status: number; data: Record<string, unknown>; retryAfter: string | null };

function parse(body: string): Record<string, unknown> {
  try {
    const v = JSON.parse(body);
    return v && typeof v === "object" && !Array.isArray(v) ? v : {};
  } catch {
    return {};
  }
}

async function send(method: "GET" | "POST" | "DELETE", path: string, body?: unknown): Promise<Answer> {
  const json = body === undefined ? undefined : JSON.stringify(body);
  if (isHubWeb()) {
    let r: Response;
    try {
      r = await hubFetch(path, { method, ...(json !== undefined && { headers: { "Content-Type": "application/json" }, body: json }) });
    } catch {
      throw new HubSyncError("unreachable", UNREACHABLE);
    }
    const data = parse(await r.text().catch(() => ""));
    // The web server's own refusals: `{error: {code, message}}` (no session, or the hub out of reach).
    const own = data.error && typeof data.error === "object" ? (data.error as { code?: string }).code : undefined;
    if (r.status === 502 && own === "unreachable") throw new HubSyncError("unreachable", UNREACHABLE);
    return { status: r.status, data, retryAfter: r.headers.get("Retry-After") };
  }
  const address = hubSession().address;
  if (!address) throw new HubSyncError("unauthorized", SIGN_IN_AGAIN, 401);
  const r = await commands.hubSyncCall(address, method, path, json ?? null);
  if (r.status === "error") {
    if (r.error === "unreachable") throw new HubSyncError("unreachable", UNREACHABLE);
    if (r.error === "not_configured" || r.error === "session_ended") throw new HubSyncError("unauthorized", SIGN_IN_AGAIN, 401);
    throw new HubSyncError("other", r.error);
  }
  return { status: r.data.status, data: parse(r.data.body), retryAfter: r.data.retryAfter };
}

function refusal(a: Answer): HubSyncError {
  const msg = typeof a.data.error === "string" ? a.data.error : null;
  switch (true) {
    case a.status === 401:
      return new HubSyncError("unauthorized", SIGN_IN_AGAIN, 401, null, a.data);
    case a.status === 403:
      return new HubSyncError("not-entitled", NOT_ENTITLED, 403, null, a.data);
    case a.status === 413:
      return new HubSyncError("full", msg ?? "The account's synced copy is full.", 413, null, a.data);
    case a.status === 429: {
      const s = Number(a.retryAfter);
      return new HubSyncError("rate-limited", msg ?? "The hub asks to wait before syncing again.", 429, Number.isFinite(s) && s > 0 ? s : 60, a.data);
    }
    case a.status >= 500:
      return new HubSyncError("unavailable", msg ?? "The hub is unavailable. Sync tries again in a minute.", a.status, null, a.data);
    default:
      return new HubSyncError("other", msg ?? "The hub refused the request.", a.status, null, a.data);
  }
}

const num = (v: unknown): number => (typeof v === "number" && Number.isFinite(v) ? v : 0);

/** The sync calls of the hub's SYNC-DOC. */
export const hubTransport: SyncTransport & { state(): Promise<{ rev: number; epoch: number }>; wipe(): Promise<void> } = {
  async read(since) {
    const a = await send("GET", `/app/v1/sync?since=${Math.max(0, Math.floor(since))}`);
    if (a.status !== 200) throw refusal(a);
    const items = Array.isArray(a.data.items) ? (a.data.items as SyncRead["items"]) : [];
    return { rev: num(a.data.rev), epoch: num(a.data.epoch), items, more: a.data.more === true };
  },
  async write(body) {
    const a = await send("POST", "/app/v1/sync", body);
    // Another computer wrote these keys first (read, combine, send again), or the copy was deleted.
    if (a.status === 409) throw a.data.behind ? new SyncBehind() : new SyncWiped();
    if (a.status !== 200) throw refusal(a);
    return { rev: num(a.data.rev), epoch: num(a.data.epoch), caught_up: a.data.caught_up === true } satisfies SyncWrite;
  },
  async state() {
    const a = await send("GET", "/app/v1/sync/state");
    if (a.status !== 200) throw refusal(a);
    return { rev: num(a.data.rev), epoch: num(a.data.epoch) };
  },
  async wipe() {
    const a = await send("DELETE", "/app/v1/sync");
    if (a.status !== 200) throw refusal(a);
  },
};
