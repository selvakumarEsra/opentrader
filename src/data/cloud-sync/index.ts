/*
 * Account sync: while signed in, the settings, watchlists, layouts, drawings, scripts, alerts, journal and private
 * ideas (keys.ts) are kept on the account, so every computer and browser signed in to it has the same ones.
 *
 * The account is the user's at the owner's market data hub (specs/account-sync.md, ASYNC-DOC): the hub sign-in
 * (data/hub/session.ts) with the `sync:rw` scope, and the hub's sync API (hub.ts).
 *
 * One window syncs (boot.ts `isSyncWindow`): it sends what changes in any window a few seconds later, and reads the
 * account's changes at start, when it gains focus, and when the account's revision moves (`/sync/state`, asked every
 * minute). The
 * values it puts in place reach the other windows like any change. In the web version one tab of the browser syncs,
 * the others follow its saved values (kv `followOtherTabs`). Nothing leaves a computer before the user said so: its
 * first sync asks (`firstSyncAsk`), and what it already has is combined with the account's, replaced by it or sent
 * in its place (engine.ts `firstSync`); every window then reloads with the result.
 *
 * Alerts run on one computer each (device.ts, alert-store `device`): the computer they were made on, until the user
 * moves one.
 */
import { createEffect, createRoot, createSignal, on } from "solid-js";
import * as kv from "../kv";
import { hasScope, hubSession, hubSignOut, initHubSession, isHubWeb } from "../hub/session";
import { compareWithCloud, firstSync, readCloud, SyncBehind, SyncWiped, type CloudCopy, type FirstSyncMode, type SyncEngine } from "./engine";
import { isSynced } from "./keys";
import { registerDevice, setAccountReader, thisDevice } from "./device";
import { HubSyncError, hubTransport, NOT_ENTITLED, SIGN_IN_AGAIN, UNREACHABLE } from "./hub";
import { alertStore } from "../alert-store";
import {
  accountOf, engineFor, holdSyncTab, isSyncWindow, readSyncState, reloadAllWindows, saveSyncState, sessionMark, setSharedEngine, setSyncEnabledFlag,
  SYNC_AVAILABLE, syncEnabled, syncStore, syncTransport, waitSyncTab,
} from "./boot";

export type SyncStatus =
  | { kind: "off" }
  | { kind: "signed-out" }
  | { kind: "starting" }
  | { kind: "choosing" }
  | { kind: "syncing"; at: number | null }
  | { kind: "ok"; at: number }
  | { kind: "error"; message: string; at: number | null };

const [status, setStatus] = createSignal<SyncStatus>({ kind: "signed-out" });
const [enabled, setEnabledSignal] = createSignal(syncEnabled());
/** The question of a first sync: how many keys the account holds, how many of this computer's differ, and whether
 *  the app was just installed here. */
export type FirstSyncAsk = { cloudKeys: number; differing: number; fresh: boolean };
const [firstAsk, setFirstAsk] = createSignal<FirstSyncAsk | null>(null);
/** This window runs the sync (null: not known yet); the others show its result. */
const [syncWindow, setSyncWindow] = createSignal<boolean | null>(null);
export { syncWindow };
/** Keys too large to sync (a symbol's drawings, a script…), by key. */
const [tooLarge, setTooLarge] = createSignal<string[]>([]);
export { status as syncStatus, enabled as syncOn, firstAsk as firstSyncAsk, tooLarge as syncTooLarge };

// ── Running ─────────────────────────────────────────────────────────────────

let engine: SyncEngine | null = null;
let pending: { cloud: CloudCopy; user: string } | null = null;
let timer: ReturnType<typeof setTimeout> | null = null;
let firstChangeAt = 0;
let running = false;
let again = false;
/** No sync request before this time (epoch ms): the hub asked to wait (429 `Retry-After`, 413 a full account). */
let holdUntil = 0;
/** The session a 401 or 403 stopped the sync under: nothing is tried again until the session changes (a sign-in). */
let blockedSession: object | null = null;
/** Changes are sent this long after the last one, and no later than MAX_WAIT after the first. */
const SEND_DELAY = 3_000;
const MAX_WAIT = 15_000;
/** The account's revision is checked this often (`/sync/state`). */
export const POLL_EVERY = 60_000;
/** A full account is tried again no faster than this. */
const FULL_WAIT = 60_000;

/** The sign-in prompt after a 401 (REQ-ASYNC-014.A2). */
const [needsSignIn, setNeedsSignIn] = createSignal(false);
export { needsSignIn as syncNeedsSignIn };

function lastAt(): number | null {
  const s = status();
  return s.kind === "ok" ? s.at : s.kind === "syncing" || s.kind === "error" ? s.at : null;
}

function errorMessage(e: unknown): string {
  if (e instanceof HubSyncError || e instanceof SyncBehind) return e.message;
  return UNREACHABLE;
}

/** A refusal the sync acts on (REQ-ASYNC-014); true when it stopped the sync. */
function refused(e: unknown, at: number | null): boolean {
  if (e instanceof SyncWiped) {
    stopWiped();
    return true;
  }
  if (e instanceof HubSyncError && (e.kind === "unauthorized" || e.kind === "not-entitled")) {
    // Sign in again: the state stays, so the same account resumes from where it was (REQ-ASYNC-014.A2).
    blockedSession = hubSession();
    stop({ kind: "error", message: e.kind === "unauthorized" ? SIGN_IN_AGAIN : NOT_ENTITLED, at });
    setNeedsSignIn(e.kind === "unauthorized");
    return true;
  }
  if (e instanceof HubSyncError && e.kind === "rate-limited") holdUntil = Date.now() + (e.retryAfter ?? 60) * 1000;
  if (e instanceof HubSyncError && e.kind === "full") holdUntil = Date.now() + FULL_WAIT;
  setStatus({ kind: "error", message: errorMessage(e), at });
  return false;
}

async function runCycle(): Promise<void> {
  if (!engine) return;
  if (Date.now() < holdUntil) return schedule(0);
  if (running) {
    again = true;
    return;
  }
  running = true;
  timer = null;
  firstChangeAt = 0;
  const at = lastAt();
  setStatus({ kind: "syncing", at });
  try {
    await engine.sync();
    setTooLarge([...engine.tooLarge]);
    setStatus({ kind: "ok", at: Date.now() });
  } catch (e) {
    if (engine) setTooLarge([...engine.tooLarge]);
    refused(e, at);
  } finally {
    running = false;
    if (again && engine) {
      again = false;
      schedule(0);
    }
  }
}

function schedule(delay: number): void {
  if (timer) clearTimeout(timer);
  timer = setTimeout(() => void runCycle(), Math.max(delay, holdUntil - Date.now()));
}

function changed(key: string): void {
  if (!engine || !isSynced(key)) return;
  engine.markDirty(key);
  const t = Date.now();
  if (!firstChangeAt) firstChangeAt = t;
  schedule(Math.max(0, Math.min(SEND_DELAY, firstChangeAt + MAX_WAIT - t)));
}

function stop(next: SyncStatus): void {
  engine = null;
  setAccountReader(null);
  // Starting: the engine made at start (boot.ts), when it is this account's, goes on.
  if (next.kind !== "starting") setSharedEngine(null);
  if (timer) clearTimeout(timer);
  timer = null;
  pending = null;
  setFirstAsk(null);
  setNeedsSignIn(false);
  setStatus(next);
}

/** The account's copy was deleted from another computer: sync stops here. */
function stopWiped(): void {
  saveSyncState(null);
  setSyncEnabledFlag(false);
  setEnabledSignal(false);
  stop({ kind: "off" });
  wipedNotice();
}
let wipedNotice: () => void = () => {};
/** The UI's message when another computer deleted the account's copy. */
export function onSyncWiped(fn: () => void): void {
  wipedNotice = fn;
}

async function begin(next: SyncEngine): Promise<void> {
  engine = next;
  setSharedEngine(next);
  // The sign-in this state goes with: the read at the next start is made with it only (boot.ts prepullCloudSync).
  const session = sessionMark(hubSession()) ?? undefined;
  if (next.state.session !== session) {
    next.state.session = session;
    saveSyncState(next.state);
  }
  // An alert about to fire here first reads whether another computer took it over.
  setAccountReader(() => next.pull());
  // The alerts made before sync run on this computer, not on every computer of the account.
  alertStore.claimUnowned(thisDevice().id);
  await runCycle();
  // After the account's registry was read: this computer's line is added to it, not set against it.
  if (engine === next) registerDevice();
}

const [ready, setReady] = createSignal(false);

/** Signed in with `sync:rw`, sync on: the engine of the account, or its first sync. */
async function reconcile(): Promise<void> {
  if (!enabled()) return stop({ kind: "off" });
  if (!ready()) return;
  const s = hubSession();
  if (!s.signedIn) return stop({ kind: "signed-out" });
  // Refused under this session (401, 403): nothing more until the user signs in again.
  if (blockedSession === s) return;
  blockedSession = null;
  if (!hasScope("sync:rw")) {
    blockedSession = s;
    return stop({ kind: "error", message: NOT_ENTITLED, at: null });
  }
  // A hub that does not say which user it is: nothing syncs.
  const id = accountOf(s);
  if (!id) return stop({ kind: "off" });
  if (engine?.state.user === id || pending?.user === id) return;
  stop({ kind: "starting" });
  const state = readSyncState();
  if (state?.user === id) return void begin(engineFor(state));
  // Another account's state: forgotten, so nothing of this account is read before the user answers.
  if (state) saveSyncState(null);
  try {
    const cloud = await readCloud(syncTransport);
    if (accountOf(hubSession()) !== id || !enabled()) return;
    pending = { cloud, user: id };
    setFirstAsk({ ...compareWithCloud(syncStore, cloud), fresh: kv.startedEmpty() });
    setStatus({ kind: "choosing" });
  } catch (e) {
    refused(e, null);
  }
}

/** What a first sync does when there is nothing to choose: the account is empty (this computer's is sent), or this
 *  computer has nothing else or was just installed (the account's is put in place). Null: the user chooses. */
export function plainFirstSync(ask: FirstSyncAsk): FirstSyncMode | null {
  if (!ask.cloudKeys) return "local";
  return !ask.differing || ask.fresh ? "combine" : null;
}

/** The user's answer to the first sync's question; "off": this computer does not sync. */
export async function finishFirstSync(mode: FirstSyncMode | "off"): Promise<void> {
  setFirstAsk(null);
  const p = pending;
  if (!p) return;
  if (mode === "off") {
    pending = null;
    return setSyncEnabled(false);
  }
  setStatus({ kind: "syncing", at: null });
  const { engine: next, applied } = firstSync(syncStore, syncTransport, p.user, p.cloud, mode, saveSyncState);
  pending = null;
  await begin(next);
  // What the account put in place is read by every window from the start.
  if (applied) await reloadAllWindows();
}

/** Sync on or off for this computer. Off forgets where it was: turned on again, it asks again what to do. */
export function setSyncEnabled(on: boolean): void {
  setSyncEnabledFlag(on);
  setEnabledSignal(on);
  if (!on) saveSyncState(null);
}

/** Reads and sends now. */
export function syncNow(): void {
  if (engine) void runCycle();
  else {
    blockedSession = null;
    void reconcile();
  }
}

/** Deletes the account's copy (`DELETE <hub>/app/v1/sync`); sync turns off here (the other computers turn off when
 *  they see the new epoch, REQ-ASYNC-012). */
export async function deleteAccountCopy(): Promise<void> {
  await hubTransport.wipe();
  setSyncEnabled(false);
}

/** The keys of the synced set stored here, and the sync state: what a browser keeps of an account. */
function syncedDataKeys(): string[] {
  return kv.keys().filter((k) => isSynced(k) || k === "ot:sync:state");
}

/**
 * Signs out of the hub. The browser version, when synced data is stored in the browser (a sync state: sync was on
 * here), first asks `confirm` (its storage is shared by whoever signs in next): confirmed, the session ends at the
 * web server first (a tab still syncing gets 401 from then on, so no removal reaches the account), then the synced
 * keys and the sync state are removed from this browser (they stay on the account); not confirmed, nothing changes
 * (REQ-ASYNC-011.A3, A4, REQ-WEBB-003.A5). Without synced data it signs out without asking and removes nothing. The
 * desktop app keeps its saved values. Returns whether it signed out (the browser version's page then reloads without
 * the removed values).
 */
export async function signOutOfHub(confirm: () => Promise<boolean>): Promise<boolean> {
  const synced = isHubWeb() ? syncedDataKeys() : [];
  if (!synced.includes("ot:sync:state")) {
    if (isHubWeb()) stop({ kind: "signed-out" });
    await hubSignOut();
    return true;
  }
  if (!(await confirm())) return false;
  stop({ kind: "signed-out" });
  await hubSignOut();
  for (const k of syncedDataKeys()) kv.removeItem(k);
  await kv.flushKv();
  return true;
}

/** Web version: one tab of the browser syncs; the next one takes over when it closes. */
async function whenSyncTab(start: () => void): Promise<void> {
  if (await holdSyncTab()) return start();
  setSyncWindow(false);
  waitSyncTab(start);
}

/** Starts the sync in the window that syncs (once); the other windows only learn that they don't. */
export async function startCloudSync(): Promise<void> {
  if (started) return;
  started = true;
  // No account sync in this build: nothing syncs.
  if (!SYNC_AVAILABLE) return;
  if (!(await isSyncWindow())) return void setSyncWindow(false);
  void whenSyncTab(() => {
    setSyncWindow(true);
    run();
  });
}

/** The account's revision and epoch, as `/sync/state` answers them: read when they moved (REQ-ASYNC-005), stopped
 *  when the epoch is new (REQ-ASYNC-012). */
export function onAccountRevision(rev: number, epoch: number): void {
  if (!engine) {
    if (status().kind === "error" && !blockedSession) void reconcile();
    return;
  }
  if (epoch !== engine.state.epoch) stopWiped();
  else if (rev > engine.state.rev || engine.hasChanges()) schedule(0);
}

/** Asks the account's revision (every minute); a refusal is shown like a cycle's. */
export async function checkAccount(): Promise<void> {
  if (blockedSession || Date.now() < holdUntil || status().kind === "choosing" || status().kind === "off" || status().kind === "signed-out") return;
  if (!engine && status().kind !== "error") return;
  try {
    const s = await hubTransport.state();
    onAccountRevision(s.rev, s.epoch);
  } catch (e) {
    refused(e, lastAt());
  }
}

let started = false;
function run(): void {
  kv.onWrite((key) => changed(key));
  void initHubSession().finally(() => setReady(true));
  setInterval(() => void checkAccount(), POLL_EVERY);
  // The window that syncs gains focus: the account's changes are read at once.
  window.addEventListener("focus", () => {
    if (engine) schedule(0);
  });
  createRoot(() => createEffect(on([ready, hubSession, enabled], () => void reconcile())));
}
