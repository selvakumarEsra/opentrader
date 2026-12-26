/*
 * The hub's portal, scripted (no browser): the admin makes the test's user, and the user goes through the sign-in and
 * consent the app opened in the system browser (the driver kept the URL). The consent's answer is the app's loopback
 * redirect, which is then fetched as the browser would: the app gets its code and makes its session.
 */
import crypto from "node:crypto";

const env = (k, d) => process.env[k] ?? d;
export const PORTAL = env("DESKTOP_E2E_HUB", "http://127.0.0.1:25088");
const ADMIN_EMAIL = env("E2E_ADMIN_EMAIL", "admin@e2e.test");
const ADMIN_BOOTSTRAP = env("E2E_ADMIN_PASSWORD", "bootstrap-pass-1234");
const ADMIN_PASSWORD = "admin-password-e2e-22"; // the hub e2e harness's, so the suites share a stack

/** A cookie jar on the portal, with its XSRF header on writes. */
export class Portal {
  constructor() {
    this.jar = new Map();
  }
  get cookieHeader() {
    return [...this.jar].map(([k, v]) => `${k}=${v}`).join("; ");
  }
  async req(method, p, json) {
    const url = new URL(p, PORTAL);
    const headers = {};
    if (url.origin === PORTAL && method !== "GET") {
      if (!this.jar.get("XSRF-TOKEN")) await this.req("GET", "/api/meta");
      headers["x-xsrf-token"] = decodeURIComponent(this.jar.get("XSRF-TOKEN") ?? "");
    }
    if (url.origin === PORTAL && this.jar.size) headers.cookie = this.cookieHeader;
    let body;
    if (json !== undefined) {
      headers["content-type"] = "application/json";
      body = JSON.stringify(json);
    }
    const r = await fetch(url, { method, headers, body, redirect: "manual" });
    if (url.origin === PORTAL)
      for (const sc of r.headers.getSetCookie()) {
        const kv = sc.split(";")[0];
        const i = kv.indexOf("=");
        const [k, v] = [kv.slice(0, i).trim(), kv.slice(i + 1).trim()];
        if (v === "" || /max-age=0/i.test(sc)) this.jar.delete(k);
        else this.jar.set(k, v);
      }
    const text = await r.text();
    let data = null;
    try {
      data = JSON.parse(text);
    } catch {}
    return { status: r.status, text, data, location: r.headers.get("location") };
  }
  login(email, password) {
    return this.req("POST", "/api/auth/login", { email, password }).then((r) => r.status);
  }
}

export async function admin() {
  const a = new Portal();
  if ((await a.login(ADMIN_EMAIL, ADMIN_BOOTSTRAP)) === 200) {
    const r = await a.req("POST", "/api/auth/password", { current: ADMIN_BOOTSTRAP, new: ADMIN_PASSWORD });
    if (r.status !== 200) throw new Error(`admin password: ${r.status} ${r.text}`);
  } else if ((await a.login(ADMIN_EMAIL, ADMIN_PASSWORD)) !== 200) throw new Error("admin login failed");
  return a;
}

/** A new user of the hub with these app scopes; signed in to the portal. `as` names it (`{name, email}`). */
export async function newUser(a, name, scopes, as = {}) {
  const run = crypto.randomBytes(3).toString("hex");
  const email = as.email ?? `${name}-${run}@e2e.test`;
  const shown = as.name ?? `${name}${run}`;
  const password = `${name}-password-${run}`;
  const c = await a.req("POST", "/api/admin/users", { email, name: shown, role: "user", password, must_change: false });
  const list = await a.req("GET", `/api/admin/users?q=${encodeURIComponent(email)}`);
  const rows = list.data?.users ?? list.data?.items ?? (Array.isArray(list.data) ? list.data : []);
  const id = c.data?.id ?? c.data?.user?.id ?? rows.find((u) => u.email === email)?.id;
  if (!id) throw new Error(`user ${email}: ${c.status} ${c.text}`);
  const g = await a.req("PUT", `/api/admin/users/${id}/app-scopes`, { scopes });
  if (g.status !== 200) throw new Error(`app scopes of ${email}: ${g.status} ${g.text}`);
  const p = new Portal();
  if ((await p.login(email, password)) !== 200) throw new Error(`login of ${email}`);
  return { email, name: shown, id, portal: p };
}

/** Goes through `authorizeUrl` (the app's) as the signed-in user: consent with India, then the loopback redirect. */
export async function consent(p, authorizeUrl, markets = ["IN"]) {
  const a = await p.req("GET", authorizeUrl);
  if (a.status !== 302 || !a.location?.includes("/oauth/consent?request=")) throw new Error(`authorize: ${a.status} ${a.location ?? a.text}`);
  const id = new URL(a.location, PORTAL).searchParams.get("request");
  const dec = await p.req("POST", `/api/oauth/requests/${id}`, { approve: true, markets });
  const back = dec.data?.redirect;
  if (dec.status !== 200 || !back?.startsWith("http://127.0.0.1:")) throw new Error(`consent: ${dec.status} ${dec.text}`);
  const r = await fetch(back, { redirect: "manual" });
  return { status: r.status, scope: new URL(authorizeUrl).searchParams.get("scope") };
}
