#!/usr/bin/env node
/*
 * The guide's capture environment against a running hub e2e stack: a hub user with the `web`, `stream:rt` and
 * `sync:rw` scopes, the server's own hub token, this repo's web server binary and the TLS front of proxy.mjs. Signs
 * the user in through the hub's OAuth (as scripts/e2e-hub/web.mjs does) and writes the session cookie to
 * $GUIDE_WORK/session.json. Runs until SIGTERM/SIGINT, then stops the server.
 *
 * Env: GUIDE_WORK (scratch folder), GUIDE_PORTAL, GUIDE_GATEWAY, GUIDE_WEB_PORT, GUIDE_PROXY_PORT, GUIDE_SERVER_BIN,
 *      GUIDE_STATIC_DIR, GUIDE_ADMIN_EMAIL, GUIDE_ADMIN_PASSWORD (the stack's bootstrap password), GUIDE_GATEWAY_TOKEN
 *      (optional: the OpenTrader gateway's token, the server's US listings), GUIDE_OWNER_SESSION=1 (also signs the stack's
 *      admin, the hub's fundamentals owner, in and writes its cookie to $GUIDE_WORK/owner-session.json: the company
 *      page's checks, check-company.mjs).
 */
import { spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { startProxy } from "./proxy.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "../..");
const env = (k, d) => process.env[k] ?? d;
const PORTAL = env("GUIDE_PORTAL", "http://127.0.0.1:25088");
const GATEWAY = env("GUIDE_GATEWAY", "http://127.0.0.1:25089");
const PORT = Number(env("GUIDE_WEB_PORT", "25480"));
const PROXY_PORT = Number(env("GUIDE_PROXY_PORT", "25443"));
const WORK = env("GUIDE_WORK", fs.mkdtempSync(path.join(process.env.TMPDIR ?? "/tmp", "ot-guide-")));
const SERVER_BIN = env("GUIDE_SERVER_BIN", path.join(ROOT, "src-tauri/target/release/opentrader-server"));
const STATIC_DIR = env("GUIDE_STATIC_DIR", path.join(ROOT, "dist-web"));
const ADMIN_EMAIL = env("GUIDE_ADMIN_EMAIL", "admin@e2e.test");
const ADMIN_BOOTSTRAP = env("GUIDE_ADMIN_PASSWORD", "bootstrap-pass-1234");
const ADMIN_PASSWORD = "admin-password-e2e-22"; // the hub e2e harness's and scripts/e2e-hub's
const PUBLIC = "https://app.e2e.test";
const LOCAL = `http://127.0.0.1:${PORT}`;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** cookies per host, redirects not followed, the public origin sent to the server's local address */
class Browser {
  jar = new Map();
  cookies(host) {
    if (!this.jar.has(host)) this.jar.set(host, new Map());
    return this.jar.get(host);
  }
  async req(method, url, { json } = {}) {
    const u = new URL(url, PUBLIC);
    const target = u.origin === PUBLIC ? LOCAL + u.pathname + u.search : u.href;
    const h = {};
    if (u.origin === PORTAL && method !== "GET") {
      if (!this.cookies(u.host).get("XSRF-TOKEN")) await this.req("GET", `${PORTAL}/api/meta`);
      h["x-xsrf-token"] = decodeURIComponent(this.cookies(u.host).get("XSRF-TOKEN") ?? "");
    }
    const ck = [...this.cookies(u.host)].map(([k, v]) => `${k}=${v}`).join("; ");
    if (ck) h.cookie = ck;
    let body;
    if (json !== undefined) {
      h["content-type"] = "application/json";
      body = JSON.stringify(json);
    }
    const r = await fetch(target, { method, headers: h, body, redirect: "manual" });
    for (const sc of r.headers.getSetCookie()) {
      const kv = sc.split(";")[0];
      const i = kv.indexOf("=");
      const [k, v] = [kv.slice(0, i).trim(), kv.slice(i + 1).trim()];
      if (v === "" || /max-age=0/i.test(sc)) this.cookies(u.host).delete(k);
      else this.cookies(u.host).set(k, v);
    }
    const text = await r.text();
    let data = null;
    try {
      data = JSON.parse(text);
    } catch {}
    return { status: r.status, text, data, location: r.headers.get("location") };
  }
}

async function adminSession() {
  const b = new Browser();
  const login = (p) => b.req("POST", `${PORTAL}/api/auth/login`, { json: { email: ADMIN_EMAIL, password: p } });
  if ((await login(ADMIN_BOOTSTRAP)).status === 200) {
    const r = await b.req("POST", `${PORTAL}/api/auth/password`, { json: { current: ADMIN_BOOTSTRAP, new: ADMIN_PASSWORD } });
    if (r.status !== 200) throw new Error(`admin password: ${r.status} ${r.text}`);
  } else if ((await login(ADMIN_PASSWORD)).status !== 200) throw new Error("admin login failed");
  return b;
}

async function main() {
  fs.mkdirSync(WORK, { recursive: true });
  const admin = await adminSession();
  const run = crypto.randomBytes(3).toString("hex");
  // a neutral account: the guide's pictures show no real user (REQ-SITE-002.A3); a second run on the same stack adds a suffix
  const email = process.env.GUIDE_USER_EMAIL ?? `trader-${run}@example.com`;
  const password = `guide-${run}-${crypto.randomBytes(6).toString("hex")}`;
  const c = await admin.req("POST", `${PORTAL}/api/admin/users`, { json: { email, name: "Trader", role: "user", password, must_change: false } });
  const list = await admin.req("GET", `${PORTAL}/api/admin/users?q=${encodeURIComponent(email)}`);
  const rows = list.data?.users ?? list.data?.items ?? (Array.isArray(list.data) ? list.data : []);
  const id = c.data?.id ?? c.data?.user?.id ?? rows.find((u) => u.email === email)?.id;
  if (!id) throw new Error(`user: ${c.status} ${c.text}`);
  const g = await admin.req("PUT", `${PORTAL}/api/admin/users/${id}/app-scopes`, { json: { scopes: ["sync:rw", "community:rw", "stream:rt", "web"] } });
  if (g.status !== 200) throw new Error(`app scopes: ${g.status} ${g.text}`);
  const t = await admin.req("POST", `${PORTAL}/api/tokens`, { json: { name: `opentrader-web-guide-${run}`, scopes: ["rest:read"], markets: ["IN"], expires_days: 2 } });
  if (!t.data?.secret) throw new Error(`server token: ${t.status} ${t.text}`);

  const cache = path.join(WORK, "web-cache");
  fs.mkdirSync(cache, { recursive: true });
  const e = {
    ...process.env,
    OPENTRADER_BIND: `127.0.0.1:${PORT}`,
    OPENTRADER_PUBLIC_URL: PUBLIC,
    OPENTRADER_ALLOWED_ORIGINS: PUBLIC,
    OPENTRADER_HUB_URL: PORTAL,
    OPENTRADER_OAUTH_CLIENT_ID: "opentrader-web",
    OPENTRADER_SESSION_KEY: crypto.randomBytes(32).toString("hex"),
    OPENTRADER_HUB_MARKET_URL: GATEWAY,
    OPENTRADER_HUB_TOKEN: t.data.secret,
    OPENTRADER_CACHE_DIR: cache,
    OPENTRADER_STATIC_DIR: STATIC_DIR,
    TZ: "Asia/Kolkata",
  };
  // The OpenTrader gateway's token for the US listings (Stock Screener, Themes): only through GUIDE_GATEWAY_TOKEN, never
  // written anywhere; without it the server has none.
  delete e.OPENTRADER_GATEWAY_TOKEN;
  if (process.env.GUIDE_GATEWAY_TOKEN) e.OPENTRADER_GATEWAY_TOKEN = process.env.GUIDE_GATEWAY_TOKEN;
  delete e.GUIDE_GATEWAY_TOKEN;
  const server = spawn(SERVER_BIN, [], { env: e, stdio: ["ignore", fs.openSync(path.join(WORK, "web-server.log"), "a"), fs.openSync(path.join(WORK, "web-server.log"), "a")] });
  const stop = () => {
    server.kill("SIGTERM");
    process.exit(0);
  };
  process.on("SIGTERM", stop);
  process.on("SIGINT", stop);
  for (let i = 0; i < 120 && !(await fetch(`${LOCAL}/api/health`).catch(() => null)); i++) await sleep(250);
  await startProxy({ listen: `127.0.0.1:${PROXY_PORT}`, target: `127.0.0.1:${PORT}`, dir: WORK });

  // the hub's sign-in: portal login, the server's gate, authorize, consent, callback
  const signIn = async (who, pass) => {
    const b = new Browser();
    const l = await b.req("POST", `${PORTAL}/api/auth/login`, { json: { email: who, password: pass } });
    if (l.status !== 200) throw new Error(`portal login: ${l.status}`);
    const r0 = await b.req("GET", `${PUBLIC}/`);
    if (r0.status !== 302) throw new Error(`gate: ${r0.status} ${r0.text.slice(0, 200)}`);
    const a = await b.req("GET", r0.location);
    const rid = new URL(a.location, PORTAL).searchParams.get("request");
    const dec = await b.req("POST", `${PORTAL}/api/oauth/requests/${rid}`, { json: { approve: true, markets: ["IN"] } });
    if (!dec.data?.redirect) throw new Error(`consent: ${dec.status} ${dec.text}`);
    await b.req("GET", dec.data.redirect);
    const session = b.cookies("app.e2e.test").get("ot_hub_session");
    if (!session) throw new Error("no session cookie");
    return { origin: PUBLIC, proxyPort: PROXY_PORT, cookie: { name: "ot_hub_session", value: session } };
  };
  fs.writeFileSync(path.join(WORK, "session.json"), JSON.stringify(await signIn(email, password)));
  if (process.env.GUIDE_OWNER_SESSION === "1") {
    // The stack's MDH_SCREENER_OWNERS is its admin: the browser version's account for the owner-only fundamentals.
    const list = await admin.req("GET", `${PORTAL}/api/admin/users?q=${encodeURIComponent(ADMIN_EMAIL)}`);
    const rows = list.data?.users ?? list.data?.items ?? (Array.isArray(list.data) ? list.data : []);
    const aid = rows.find((u) => u.email === ADMIN_EMAIL)?.id;
    const ga = await admin.req("PUT", `${PORTAL}/api/admin/users/${aid}/app-scopes`, { json: { scopes: ["sync:rw", "stream:rt", "web"] } });
    if (ga.status !== 200) throw new Error(`admin app scopes: ${ga.status} ${ga.text}`);
    fs.writeFileSync(path.join(WORK, "owner-session.json"), JSON.stringify(await signIn(ADMIN_EMAIL, ADMIN_PASSWORD)));
  }
  console.log(`guide-shots env: up (server ${LOCAL}, ${PUBLIC} on 127.0.0.1:${PROXY_PORT}), session in ${WORK}/session.json`);
  if (process.send) process.send("ready");
  await new Promise(() => {});
}
main().catch((err) => {
  console.error(`guide-shots env: ${err.message}`);
  process.exit(1);
});
