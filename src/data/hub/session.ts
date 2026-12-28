/*
 * The session at the owner's market data hub (specs/hub-sign-in.md, HSI-DOC): the one module the rest of the app
 * uses to know who is signed in and to call the hub.
 *
 *   hubSession()                  reactive: { signedIn, address, email, name, scopes, persisted, message }
 *   hubSigningIn()                reactive: a sign-in waits for the browser (the Sign in button is busy)
 *   hasScope(scope)               the session was granted `scope` ("rest:read" | "sync:rw" | "community:rw" |
 *                                 "stream:rt" | "web"); false while signed out
 *   hubSignIn(address?)           signs in (desktop: system browser + loopback; browser version: the page goes to
 *                                 the web server's /hub-auth/start). A click while one waits starts it over. Rejects
 *                                 with the message to show; `HUB_CANCELLED` when the user gave up or started again.
 *   cancelHubSignIn()             ends the waiting sign-in at once
 *   hubSignOut()                  revoked at the hub, forgotten here, every window signed out
 *   onHubSessionChange(fn)        fn(change, session) on "signed-in" | "signed-out" | "account-switched" |
 *                                 "updated" (scopes); returns the unsubscribe function
 *   hubAuthHeader()               the `Authorization` value for a hub call: the session's access token (refreshed
 *                                 when due) while signed in, else the token pasted in Settings, else null
 *                                 (REQ-HSI-008). Always null in the browser version: its page holds no hub token.
 *   hubFetch(path, init?)         a hub call with that header (desktop: `<hub address><path>`; browser version:
 *                                 `/hub<path>` on the web server, which attaches the token). A 401 is retried once
 *                                 after a refresh; a session the hub ended signs the app out (REQ-HSI-005).
 *   hubBaseUrl()                  the checked hub address (desktop) or "/hub" (browser version); null when unset
 *   hubAccountView(session, addressSet)  what Settings > Market data hub shows of the account
 *
 * The desktop's tokens stay in Rust (src-tauri/src/hub_session.rs, the OS keychain): calls Rust makes itself use
 * `hub_session::send`. Nothing here writes a token to `kv`, the log or an error (REQ-HSI-004).
 */
import { createSignal } from "solid-js";
import { commands, events, type HubSessionView } from "../../bindings";
import { settings } from "../../window/header/app-settings/store";
import { hubAddressOk } from "../company-page";

export type HubScope = "rest:read" | "sync:rw" | "community:rw" | "stream:rt" | "web";
export type HubSession = HubSessionView;
export type HubSessionChange = "signed-in" | "signed-out" | "account-switched" | "updated";

/** The rejection of a sign-in the user gave up or started again: show nothing. */
export const HUB_CANCELLED = "cancelled";

const SIGNED_OUT: HubSession = { signedIn: false, address: null, userId: null, email: null, name: null, scopes: [], persisted: true, message: null };

/** The browser version (`--mode web`): the web server holds the session. */
export const isHubWeb = (): boolean => import.meta.env.MODE === "web";

const [hubSession, setHubSession] = createSignal<HubSession>(SIGNED_OUT);
const [hubSigningIn, setSigningIn] = createSignal(false);
export { hubSession, hubSigningIn };

const listeners = new Set<(change: HubSessionChange, session: HubSession) => void>();

/** Called on sign-in, sign-out, account switch and scope changes, in every window. */
export function onHubSessionChange(fn: (change: HubSessionChange, session: HubSession) => void): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}

function changeOf(prev: HubSession, next: HubSession): HubSessionChange | null {
  if (!prev.signedIn && next.signedIn) return "signed-in";
  if (prev.signedIn && !next.signedIn) return "signed-out";
  if (prev.signedIn && (prev.address !== next.address || prev.userId !== next.userId || prev.email !== next.email)) return "account-switched";
  if (prev.scopes.join(" ") !== next.scopes.join(" ") || prev.persisted !== next.persisted || prev.message !== next.message) return "updated";
  return null;
}

/** Takes a new view of the session and tells the listeners what changed. */
function apply(next: HubSession): void {
  const prev = hubSession();
  setHubSession(next);
  const change = changeOf(prev, next);
  if (change) for (const fn of [...listeners]) fn(change, next);
}

/** The features Settings lists, with the scope each needs (REQ-HSI-006). */
export const HUB_FEATURES: { scope: HubScope; label: string }[] = [
  { scope: "rest:read", label: "Market data" },
  { scope: "sync:rw", label: "Sync" },
  { scope: "community:rw", label: "Community" },
  { scope: "stream:rt", label: "Real-time" },
];

export type HubAccountView =
  | { kind: "address-needed" }
  | { kind: "signed-out"; message: string | null }
  | { kind: "signed-in"; who: string; untilClose: boolean; features: { scope: HubScope; label: string; granted: boolean }[] };

/** What Settings shows of the account: the address to set first (REQ-HSI-001.A2), Sign in with the reason the last
 *  session ended (REQ-HSI-005.A4), or the account, whether it lasts only until the app closes (REQ-HSI-004.A2) and
 *  which features the hub granted (REQ-HSI-006.A2). */
export function hubAccountView(s: HubSession, addressSet: boolean): HubAccountView {
  if (s.signedIn) {
    const who = s.name && s.email ? `${s.name} (${s.email})` : (s.email ?? s.name ?? "");
    return { kind: "signed-in", who, untilClose: !s.persisted, features: HUB_FEATURES.map((f) => ({ ...f, granted: s.scopes.includes(f.scope) })) };
  }
  return addressSet ? { kind: "signed-out", message: s.message } : { kind: "address-needed" };
}

export function hasScope(scope: HubScope): boolean {
  const s = hubSession();
  return s.signedIn && s.scopes.includes(scope);
}

/** The checked hub address (no trailing slash), or "/hub" in the browser version; null when not set. */
export function hubBaseUrl(): string | null {
  if (isHubWeb()) return "/hub";
  const a = settings.hubAddress.trim().replace(/\/+$/, "");
  return a && hubAddressOk(a) ? a : null;
}

// ── the browser version: the web server's session (crates/server/src/hub_auth.rs)

async function readWebSession(): Promise<void> {
  try {
    const r = await fetch("/hub-auth/session", { credentials: "same-origin" });
    if (!r.ok) return apply(SIGNED_OUT);
    const v = (await r.json()) as Partial<HubSession>;
    apply({ ...SIGNED_OUT, signedIn: !!v.signedIn, userId: v.userId ?? null, email: v.email ?? null, name: v.name ?? null, scopes: v.scopes ?? [], address: location.origin });
  } catch {
    apply(SIGNED_OUT);
  }
}

let initStarted = false;
/** Reads the session (once per window) and follows its changes made in other windows. */
export async function initHubSession(): Promise<void> {
  if (initStarted) return;
  initStarted = true;
  if (isHubWeb()) {
    // Another tab may have signed in or out: read again when this one comes back.
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "visible") void readWebSession();
    });
    return readWebSession();
  }
  await events.hubSessionChanged.listen((e) => apply(e.payload.session));
  apply(await commands.hubSessionGet());
}

let attempt = 0;

/** Signs in at `address` (Settings' by default). See the header for its outcomes. */
export async function hubSignIn(address: string = settings.hubAddress): Promise<void> {
  if (isHubWeb()) {
    location.assign("/hub-auth/start");
    return;
  }
  const mine = ++attempt;
  setSigningIn(true);
  try {
    const r = await commands.hubSignIn(address);
    if (r.status === "error") throw new Error(r.error);
    apply(r.data);
  } finally {
    if (attempt === mine) setSigningIn(false);
  }
}

export function cancelHubSignIn(): void {
  attempt++;
  setSigningIn(false);
  if (!isHubWeb()) void commands.hubSignInCancel();
}

export async function hubSignOut(): Promise<void> {
  if (isHubWeb()) {
    await fetch("/hub-auth/sign-out", { method: "POST", credentials: "same-origin" }).catch(() => {});
    apply(SIGNED_OUT);
    return;
  }
  apply(await commands.hubSignOut());
}

/** The `Authorization` value for a hub call (REQ-HSI-008); null in the browser version or when nothing is set. */
export async function hubAuthHeader(): Promise<string | null> {
  if (isHubWeb()) return null;
  const address = hubBaseUrl();
  if (!address) return null;
  return commands.hubAuthHeader(address).catch(() => null);
}

/** No hub address, or neither a session nor a pasted token. */
export class HubNotConfigured extends Error {
  constructor() {
    super("not_configured");
  }
}

/** A hub call to `path` (starting with "/", e.g. "/app/v1/sync/state"). */
export async function hubFetch(path: string, init: RequestInit = {}): Promise<Response> {
  const p = path.startsWith("/") ? path : `/${path}`;
  if (isHubWeb()) {
    const r = await fetch(`/hub${p}`, { ...init, credentials: "same-origin" });
    // The web server ended the session (the hub refused its refresh): signed out here too.
    if (r.status === 401 && hubSession().signedIn) void readWebSession();
    return r;
  }
  const address = hubBaseUrl();
  const auth = address ? await hubAuthHeader() : null;
  if (!address || !auth) throw new HubNotConfigured();
  const send = (a: string) => {
    const headers = new Headers(init.headers);
    headers.set("Authorization", a);
    return fetch(`${address}${p}`, { ...init, headers });
  };
  const first = await send(auth);
  if (first.status !== 401) return first;
  // One refresh and one retry; a session the hub ended is signed out in Rust, and no pasted token is tried
  // instead (REQ-HSI-008.A4).
  const again = await commands.hubAuthRetry(address, auth).catch(() => null);
  return again ? send(again) : first;
}
