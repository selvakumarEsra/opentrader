/*
 * The Community's member (specs/hub-community.md REQ-COMC-002, REQ-COMC-004): the Community does not sign in on its
 * own. The app uses the hub session (src/data/hub/session.ts, HSI-DOC), and the member is `GET /me` once signed in
 * with the `community:rw` scope. The website, served by the hub, uses the portal's sign-in cookie: it is signed in
 * when `GET /me` answers, and signs in on the portal's own page, coming back to the page it was on.
 *
 *   me()        the member, or null (signed out, no access, or not loaded yet)
 *   access()    "signed-out" | "no-community" (the hub did not grant `community:rw`) | "member"
 *   ready()     the first look at the session is done
 */
import { createSignal } from "solid-js";
import { COMMUNITY_ENABLED, CommunityError, SITE, SITE_BASE, api, setUnauthorizedHandler, type Me } from "./api";
import { hasScope, hubSession, hubSignIn, initHubSession, onHubSessionChange, HUB_CANCELLED } from "../hub/session";

export type Access = "signed-out" | "no-community" | "member";

const [me, setMe] = createSignal<Me | null>(null);
const [ready, setReady] = createSignal(false);
const [signingIn, setSigningIn] = createSignal(false);
const [siteAccess, setSiteAccess] = createSignal<Access>("signed-out");
/** The member (null: no member), once `initSession` settled. */
export { me, ready, signingIn };

/** Whether the Community can be used, and if not, why. */
export function access(): Access {
  if (SITE) return siteAccess();
  if (!hubSession().signedIn) return "signed-out";
  return hasScope("community:rw") ? "member" : "no-community";
}

setUnauthorizedHandler(() => {
  setMe(null);
  if (SITE) setSiteAccess("signed-out");
});

/** Loads the member, or forgets it when there is no access. */
export async function refreshMe(): Promise<void> {
  if (!COMMUNITY_ENABLED || (!SITE && access() !== "member")) {
    setMe(null);
    return;
  }
  try {
    const m = await api.me();
    setMe(m);
    if (SITE) setSiteAccess("member");
  } catch (e) {
    setMe(null);
    if (SITE && e instanceof CommunityError) setSiteAccess(e.status === 403 ? "no-community" : "signed-out");
    if (!(e instanceof CommunityError) || (e.status !== 401 && e.status !== 403)) throw e;
  }
}

let initStarted = false;
/** Reads the session (once) and follows the hub session's changes. */
export async function initSession(): Promise<void> {
  if (initStarted) return;
  initStarted = true;
  if (!COMMUNITY_ENABLED) {
    setReady(true);
    return;
  }
  if (!SITE) {
    await initHubSession().catch(() => {});
    onHubSessionChange(() => void refreshMe().catch(() => {}));
  }
  await refreshMe().catch(() => {});
  setReady(true);
}

/** The hub's sign-in door, coming back to `back` (a path under the website's base, REQ-COMC-004.A2): `/login?next=`
 *  sends a signed-out visitor to the portal's sign-in (and password change), then loads `next` in full; a signed-in
 *  one goes straight there. Another path comes back to the site's home. */
export function portalSignInUrl(back: string = location.pathname + location.search + location.hash): string {
  const next = back.startsWith(SITE_BASE + "/") || back === SITE_BASE ? back : `${SITE_BASE}/`;
  return `${location.origin}/login?${new URLSearchParams({ next }).toString()}`;
}

/** Signs in: through the hub session in the app (the same sign-in as Settings), on the portal's page on the website.
 *  Rejects with "cancelled" when the user gave up. */
export async function signIn(): Promise<void> {
  if (!COMMUNITY_ENABLED) throw new Error("Community is off in this build.");
  if (SITE) {
    location.assign(portalSignInUrl());
    return;
  }
  setSigningIn(true);
  try {
    await hubSignIn();
  } catch (e) {
    throw e instanceof Error && e.message === HUB_CANCELLED ? new Error("cancelled") : e;
  } finally {
    setSigningIn(false);
  }
  await refreshMe().catch(() => {});
}

export function cancelSignIn(): void {
  setSigningIn(false);
}

/** Signs the app out of the hub (REQ-COMC-002.A4): the Community and Settings follow. The website signs out of the
 *  portal. */
export async function signOut(): Promise<void> {
  if (SITE) {
    // The portal's sign-out takes its anti-forgery cookie back as a header.
    const xsrf = /(?:^|;\s*)XSRF-TOKEN=([^;]+)/.exec(document.cookie)?.[1];
    await fetch(`${location.origin}/api/auth/logout`, {
      method: "POST",
      credentials: "same-origin",
      headers: xsrf ? { "X-XSRF-TOKEN": decodeURIComponent(xsrf) } : {},
    }).catch(() => {});
    setMe(null);
    setSiteAccess("signed-out");
    return;
  }
  // The app's one hub sign-out flow: it asks first when synced data would leave the browser (REQ-WEBB-003.A5).
  const { signOutFromHub } = await import("../../window/shell/hub-sign-out");
  if (await signOutFromHub()) setMe(null);
}
