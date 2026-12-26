/*
 * Account sync at start, before the app's modules read their saved values: the account's changes since the last
 * run are read (for a short while at most) and put in place, so the app opens with them. The engine made here is
 * the one the sync then keeps using (./index.ts). Only the window that syncs (the main window, a browser tab of the
 * web version, not an embedded chart) does it.
 */
import * as kv from "../kv";
import type { HubSession } from "../hub/session";
import { fingerprint, SyncEngine, type SyncState, type SyncStore, type SyncTransport } from "./engine";
import { hubTransport } from "./hub";
import { appliesAtStart, isSynced } from "./keys";

const STATE_KEY = "ot:sync:state";
const ENABLED_KEY = "ot:sync:enabled";
/** Every window reloads after a first sync put the account's values in place. */
const RELOAD_EVENT = "cloud-sync://reload";
/** The web version's lock: the tab holding it syncs. */
const SYNC_LOCK = "ot-account-sync";
const isTauri = (): boolean => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** Account sync is in this build: the feature switch of the web build (upstream 5ab3a3a5), now that the hub's sync
 *  module is live; `VITE_HUB_SYNC=0` leaves it out of any build (REQ-ASYNC-001). */
export const SYNC_AVAILABLE = import.meta.env.VITE_HUB_SYNC !== "0";

export const syncStore: SyncStore = { keys: kv.keys, get: kv.getItem, put: (key, value) => kv.applyFromSync(key, value, appliesAtStart(key)) };
/** The hub's sync API (hub.ts): a write refused with 409 is `SyncBehind` or `SyncWiped` there. */
export const syncTransport: SyncTransport = hubTransport;

/** The account a sync state belongs to: the hub's user id at that hub (null: no id, nothing syncs). */
export function accountOf(s: HubSession): string | null {
  return s.signedIn && s.userId && s.address ? `${s.userId}@${s.address}` : null;
}

/** Sync is on for this computer (the default once signed in). */
export const syncEnabled = (): boolean => kv.getItem(ENABLED_KEY) !== "0";
export function setSyncEnabledFlag(on: boolean): void {
  kv.setItem(ENABLED_KEY, on ? "1" : "0");
}

export function readSyncState(): SyncState | null {
  try {
    const s = JSON.parse(kv.getItem(STATE_KEY) ?? "null");
    const valid = s && typeof s.user === "string" && typeof s.rev === "number" && typeof s.epoch === "number" && s.base && typeof s.base === "object";
    return valid && (s.session === undefined || typeof s.session === "string") ? s : null;
  } catch {
    return null;
  }
}

export function saveSyncState(s: SyncState | null): void {
  if (s) kv.setItem(STATE_KEY, JSON.stringify(s));
  else kv.removeItem(STATE_KEY);
}

let shared: SyncEngine | null = null;
/** The engine of the account in `state` (the one made at start when it is that account's). */
export function engineFor(state: SyncState): SyncEngine {
  if (!shared || shared.state.user !== state.user) shared = new SyncEngine(syncStore, syncTransport, state, saveSyncState);
  return shared;
}
export function setSharedEngine(engine: SyncEngine | null): void {
  shared = engine;
}

/** This window syncs: the desktop app's main window, or the web version's page (not an embed, not a tool window). */
export async function isSyncWindow(): Promise<boolean> {
  if (new URLSearchParams(location.search).get("view")) return false;
  const { embedConfig } = await import("../../embed/config");
  if (embedConfig()) return false;
  if (!isTauri()) return true;
  const { getCurrentWebviewWindow } = await import("@tauri-apps/api/webviewWindow");
  return getCurrentWebviewWindow().label === "main";
}

/** The sign-in a sync state belongs to (SyncState `session`): a fingerprint of the hub session's account. The hub's
 *  tokens are refreshed and never reach this page in the browser version, so the session is known by its account. */
export function sessionMark(s: HubSession): string | null {
  const account = accountOf(s);
  return account ? fingerprint(account) : null;
}

let tabLock: Promise<boolean> | null = null;
/** The web version: this tab takes the sync lock when no other tab holds it, and keeps it while it is open; false
 *  when another tab has it. The desktop app has no lock (its main window syncs). */
export function holdSyncTab(): Promise<boolean> {
  const locks = isTauri() || typeof navigator === "undefined" ? undefined : navigator.locks;
  if (!locks) return Promise.resolve(true);
  tabLock ??= new Promise<boolean>((resolve) => {
    void locks.request(SYNC_LOCK, { ifAvailable: true }, (lock) => {
      resolve(!!lock);
      return lock ? new Promise<void>(() => {}) : undefined;
    });
  });
  return tabLock;
}

/** The web version: `start` runs once this tab holds the sync lock (when the tab that held it closes). */
export function waitSyncTab(start: () => void): void {
  void navigator.locks.request(SYNC_LOCK, () => new Promise<void>(() => start()));
}

/** Reads the account's changes before the app starts, for `waitMs` at most (the rest arrives while it runs). Only
 *  with the hub session the state was made with: signed in to another account since, nothing is read and this
 *  computer asks first (REQ-ASYNC-011.A2). */
export async function prepullCloudSync(waitMs = 1500): Promise<void> {
  try {
    const state = readSyncState();
    if (!SYNC_AVAILABLE || !state || !syncEnabled() || !(await isSyncWindow()) || !(await holdSyncTab())) return;
    const pulled = (async () => {
      const { hasScope, hubSession, initHubSession } = await import("../hub/session");
      await initHubSession();
      if (!hasScope("sync:rw") || !state.session || state.session !== sessionMark(hubSession())) return;
      await engineFor(state).pull();
    })().catch(() => undefined);
    await Promise.race([pulled, new Promise((r) => setTimeout(r, waitMs))]);
  } catch (e) {
    console.warn("[sync] start", e);
  }
}

/** Reloads every window of the app (after a first sync), the changes saved first. */
export async function reloadAllWindows(): Promise<void> {
  await kv.flushKv();
  if (isTauri()) {
    const { emit } = await import("@tauri-apps/api/event");
    await emit(RELOAD_EVENT);
  }
  location.reload();
}

/** Each window of the desktop app follows `reloadAllWindows`; each tab of the web version follows the synced keys
 *  the other tabs change. */
export function followSyncReload(): void {
  if (!SYNC_AVAILABLE) return;
  if (!isTauri()) return void kv.followOtherTabs(isSynced);
  void import("@tauri-apps/api/event").then(({ listen }) => listen(RELOAD_EVENT, () => location.reload()));
}
