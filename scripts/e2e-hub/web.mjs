#!/usr/bin/env node
/*
 * The browser version against a running market data hub, end to end (specs/web-build.md WEBB-DOC, hub-sign-in.md,
 * account-sync.md, hub-community.md, hub-live-stream.md, usage-events.md): the hub of the e2e stack
 * (market-data-hub deploy/tests/e2e/stack.sh, native mode) and this repo's web server binary, configured with the
 * names of the hub's deploy/docker-compose.opentrader-web.prod.yml. A scripted browser (cookies, no redirects
 * followed) signs users in through the hub portal's OAuth and drives the server's routes.
 *
 * The server's public origin is https://app.e2e.test (registered at the hub as the opentrader-web redirect
 * `<it>/auth/callback`); the scripted browser maps it to the server's local address, as the hub's Cloudflare tunnel
 * maps app.<hub host> to the container.
 *
 * Run by run.sh (which brings the hub up and down); on its own:
 *   node scripts/e2e-hub/web.mjs   with E2E_SERVER_BIN, E2E_WORK and the stack's defaults (ports 25088/25089/...)
 *
 * Container mode (E2E_WEB_IMAGE=<image>, e.g. opentrader-web:e2e built from src-tauri/crates/server/Dockerfile): the
 * server is that image in a container `ot-e2e-web-<run>` on the hub stack's Docker network (E2E_DOCKER_NETWORK,
 * default mdh-e2e-net), with the compose file's settings: the image's own static folder, a named cache volume on
 * /data, metrics on 0.0.0.0:9467, its ports published on 127.0.0.1 only. The hub's binaries run on this computer: the
 * container reaches the gateway's Market API over the network at E2E_HUB_HOST (default host.docker.internal), as the
 * hub's `http://gateway:8089`. The hub's public origin (OPENTRADER_HUB_URL) must be the portal's issuer, which the
 * e2e stack sets to http://127.0.0.1:25088, and the same address for the browser and the server, as a public DNS name
 * is in production: a forwarder container `ot-e2e-web-<run>-hub` (alpine + socat) in the server container's network
 * namespace makes that address reach the portal. The image's user, allocator setting, ports and the compose health
 * check are checked too. The containers, the volume and the log (kept as web-server.log in E2E_WORK) are removed at
 * the end.
 * Exit status 0 when every check passed.
 */
import { spawn, spawnSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import net from "node:net";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "../..");
const env = (k, d) => process.env[k] ?? d;
const PORTAL = env("E2E_PORTAL", "http://127.0.0.1:25088");
const GATEWAY = env("E2E_GATEWAY", "http://127.0.0.1:25089");
const CH = env("E2E_CH", "http://127.0.0.1:25123");
const NATS = env("E2E_NATS", "127.0.0.1:25422");
const ADMIN_EMAIL = env("E2E_ADMIN_EMAIL", "admin@e2e.test");
const ADMIN_BOOTSTRAP = env("E2E_ADMIN_PASSWORD", "bootstrap-pass-1234");
const ADMIN_PASSWORD = "admin-password-e2e-22"; // the hub e2e harness's, so both suites share a stack
const PUBLIC = env("E2E_WEB_ORIGIN", "https://app.e2e.test");
const PORT = Number(env("E2E_WEB_PORT", "25480"));
const METRICS_PORT = Number(env("E2E_WEB_METRICS_PORT", "25481"));
const LOCAL = `http://127.0.0.1:${PORT}`;
const WORK = env("E2E_WORK", fs.mkdtempSync(path.join(process.env.TMPDIR ?? "/tmp", "ot-e2e-")));
const SERVER_BIN = env("E2E_SERVER_BIN", path.join(ROOT, "src-tauri/target/release/opentrader-server"));
const IMAGE = env("E2E_WEB_IMAGE", "");
/**
 * The OpenTrader gateway's token for US listings (OT_GATEWAY_TOKEN; OPENTRADER_GATEWAY_TOKEN also read): handed to the
 * server through the environment only, never written or printed. With it, /api/health is expected to answer 200 and
 * the "us" checks run against the real gateway.
 */
const GATEWAY_TOKEN = process.env.OT_GATEWAY_TOKEN || process.env.OPENTRADER_GATEWAY_TOKEN || "";
const DOCKER_NETWORK = env("E2E_DOCKER_NETWORK", "mdh-e2e-net");
/** seed: the stack's seed values are checked; real: the stack holds real data (run.sh E2E_HUB_DATA), checked by shape */
const REAL = env("E2E_HUB_DATA", "seed") === "real";
/** RELIANCE's instrument token on the stack: the NATS subjects of the stream checks (run.sh reads it from ClickHouse) */
const REL_TOKEN = env("E2E_RELIANCE_TOKEN", "2885");
const HUB_HOST = env("E2E_HUB_HOST", "host.docker.internal");
const STATIC_DIR = env("E2E_STATIC_DIR", path.join(ROOT, "dist-web"));
const RUN = crypto.randomBytes(3).toString("hex");

// ── results ──
const results = [];
let area = "setup";
function check(ok, what, detail) {
  results.push({ area, ok: !!ok, what });
  console.log(`${ok ? "  ok  " : "  FAIL"} [${area}] ${what}${ok || detail === undefined ? "" : ` — ${typeof detail === "string" ? detail : JSON.stringify(detail)}`.slice(0, 600)}`);
  return !!ok;
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function eventually(ms, f) {
  const end = Date.now() + ms;
  for (;;) {
    const v = await f();
    if (v || Date.now() > end) return v;
    await sleep(250);
  }
}

// ── a scripted browser: cookies per host, redirects not followed, the public origin mapped to the server ──
class Browser {
  constructor(name) {
    this.name = name;
    this.jar = new Map(); // host -> Map(name -> value)
  }
  cookies(host) {
    if (!this.jar.has(host)) this.jar.set(host, new Map());
    return this.jar.get(host);
  }
  cookieHeader(url) {
    const c = this.cookies(new URL(url).host);
    return [...c].map(([k, v]) => `${k}=${v}`).join("; ");
  }
  cookie(url, name) {
    return this.cookies(new URL(url).host).get(name);
  }
  /** fetch on `url` (public or hub), the public origin sent to the server's local address */
  async req(method, url, { body, headers = {}, json } = {}) {
    const u = new URL(url, PUBLIC);
    const target = u.origin === PUBLIC ? LOCAL + u.pathname + u.search : u.href;
    const h = { ...headers };
    if (u.origin === PORTAL && method !== "GET") {
      if (!this.cookie(PORTAL, "XSRF-TOKEN")) await this.req("GET", `${PORTAL}/api/meta`);
      h["x-xsrf-token"] = decodeURIComponent(this.cookie(PORTAL, "XSRF-TOKEN") ?? "");
    }
    const ck = this.cookieHeader(u.href);
    if (ck && !h.cookie) h.cookie = ck;
    if (json !== undefined) {
      h["content-type"] = "application/json";
      body = JSON.stringify(json);
    }
    const r = await fetch(target, { method, headers: h, body, redirect: "manual" });
    for (const sc of r.headers.getSetCookie()) {
      const [kv, ...attrs] = sc.split(";");
      const i = kv.indexOf("=");
      const [k, v] = [kv.slice(0, i).trim(), kv.slice(i + 1).trim()];
      const gone = attrs.some((a) => /^\s*max-age=0\s*$/i.test(a)) || v === "";
      if (gone) this.cookies(u.host).delete(k);
      else this.cookies(u.host).set(k, v);
    }
    const text = await r.text();
    let data = null;
    try {
      data = JSON.parse(text);
    } catch {}
    return { status: r.status, headers: r.headers, text, data, location: r.headers.get("location") };
  }
  get(url, o) {
    return this.req("GET", url, o);
  }
  /** a call of the page: same origin, so the Origin header is the public origin */
  api(method, p, json) {
    return this.req(method, `${PUBLIC}${p}`, { json, headers: { origin: PUBLIC } });
  }
  async loginPortal(email, password) {
    const r = await this.req("POST", `${PORTAL}/api/auth/login`, { json: { email, password } });
    if (r.status !== 200 && process.env.E2E_DEBUG) console.error(`login ${email}: ${r.status} ${r.text}`);
    return r.status;
  }
  /**
   * Opens `start` on the server signed out and goes through the hub's sign-in and consent. Answers the server's
   * last answer (the callback's) and whether a session cookie was set.
   */
  async signInWeb(start = "/", markets = ["IN"]) {
    const r0 = await this.get(`${PUBLIC}${start}`);
    if (r0.status !== 302 || !r0.location?.startsWith(`${PORTAL}/oauth/authorize?`)) return { step: "gate", r: r0 };
    let a = await this.get(r0.location);
    if (a.status !== 302) return { step: "authorize", r: a };
    if (!a.location.includes("/oauth/consent?request=")) return { step: "authorize (no portal session?)", r: a };
    const id = new URL(a.location, PORTAL).searchParams.get("request");
    const info = await this.get(`${PORTAL}/api/oauth/requests/${id}`);
    const dec = await this.req("POST", `${PORTAL}/api/oauth/requests/${id}`, { json: { approve: true, markets } });
    const back = dec.data?.redirect;
    if (dec.status !== 200 || !back?.startsWith(`${PUBLIC}/auth/callback?`)) return { step: "consent", r: dec, info };
    const cb = await this.get(back);
    return { step: "done", r: cb, info: info.data, cookie: this.cookie(PUBLIC, "ot_hub_session") };
  }
}

// ── the hub: admin and users ──
async function adminSession() {
  const b = new Browser("admin");
  if ((await b.loginPortal(ADMIN_EMAIL, ADMIN_BOOTSTRAP)) === 200) {
    const r = await b.req("POST", `${PORTAL}/api/auth/password`, { json: { current: ADMIN_BOOTSTRAP, new: ADMIN_PASSWORD } });
    if (r.status !== 200) throw new Error(`admin password: ${r.status} ${r.text}`);
  } else if ((await b.loginPortal(ADMIN_EMAIL, ADMIN_PASSWORD)) !== 200) {
    throw new Error("admin login failed");
  }
  return b;
}

async function user(admin, name, appScopes) {
  const email = `${name}-${RUN}@e2e.test`;
  const password = `${name}-password-${RUN}`;
  const c = await admin.req("POST", `${PORTAL}/api/admin/users`, { json: { email, name: `${name}${RUN}`, role: "user", password, must_change: false } });
  const list = await admin.get(`${PORTAL}/api/admin/users?q=${encodeURIComponent(email)}`);
  const rows = list.data?.users ?? list.data?.items ?? (Array.isArray(list.data) ? list.data : []);
  const id = c.data?.id ?? c.data?.user?.id ?? rows.find((u) => u.email === email)?.id;
  if (!id) throw new Error(`user ${email}: ${c.status} ${c.text} / ${list.status} ${list.text.slice(0, 300)}`);
  const g = await admin.req("PUT", `${PORTAL}/api/admin/users/${id}/app-scopes`, { json: { scopes: appScopes } });
  if (g.status !== 200) throw new Error(`app scopes of ${email}: ${g.status} ${g.text}`);
  return { name, email, password, id };
}

/** A browser of `u`, signed in to the portal and then to the web app. */
async function webUser(u, label = u.name) {
  const b = new Browser(label);
  const st = await b.loginPortal(u.email, u.password);
  if (st !== 200) throw new Error(`portal login of ${u.email}: ${st}`);
  const s = await b.signInWeb();
  return { b, s };
}

// ── NATS (core protocol over TCP, fire-and-forget, as the realtime loader publishes) ──
async function natsPublish(messages) {
  const [host, port] = NATS.split(":");
  await new Promise((resolve, reject) => {
    const s = net.connect(Number(port), host, () => {
      let out = 'CONNECT {"verbose":false,"pedantic":false}\r\n';
      for (const [subject, payload] of messages) out += `PUB ${subject} ${Buffer.byteLength(payload)}\r\n${payload}\r\n`;
      out += "PING\r\n";
      s.write(out);
    });
    s.on("data", (d) => {
      if (d.toString().includes("PONG")) {
        s.end();
        resolve();
      }
    });
    s.on("error", reject);
    setTimeout(() => reject(new Error("nats: no PONG")), 5000);
  });
}

// ── WebSockets through the server ──
function wsOpen(b, p) {
  const ws = new WebSocket(`${LOCAL.replace("http", "ws")}${p}`, { headers: { cookie: b.cookieHeader(PUBLIC), origin: PUBLIC } });
  const box = { ws, messages: [], closed: null, opened: false };
  ws.onopen = () => (box.opened = true);
  ws.onmessage = (e) => {
    // The hub's stream sends its messages in arrays; a live room one object a message.
    try {
      const v = JSON.parse(e.data);
      box.messages.push(...(Array.isArray(v) ? v : [v]));
    } catch {
      box.messages.push(e.data);
    }
  };
  ws.onclose = (e) => (box.closed = { code: e.code, reason: e.reason });
  ws.onerror = () => {};
  return box;
}
/** The status of a WebSocket upgrade refused before the upgrade. */
function upgradeStatus(b, p) {
  return new Promise((resolve) => {
    const req = http.request(`${LOCAL}${p}`, {
      headers: {
        connection: "Upgrade", upgrade: "websocket", "sec-websocket-version": "13", "sec-websocket-key": crypto.randomBytes(16).toString("base64"),
        cookie: b.cookieHeader(PUBLIC), origin: PUBLIC,
      },
    });
    req.on("response", (r) => resolve(r.statusCode));
    req.on("upgrade", (r, sock) => {
      sock.destroy();
      resolve(r.statusCode);
    });
    req.on("error", () => resolve(0));
    req.end();
  });
}

async function chCount(q) {
  const r = await fetch(`${CH}/`, { method: "POST", body: q });
  return Number((await r.text()).trim());
}

// ── the web server ──
let server = null;
const CONTAINER = `ot-e2e-web-${RUN}`;
const VOLUME = `ot-e2e-web-cache-${RUN}`;
const FORWARDER = `${CONTAINER}-hub`;
function docker(args, opts = {}) {
  const r = spawnSync("docker", args, { encoding: "utf8", ...opts });
  return { status: r.status, out: (r.stdout ?? "").trim(), err: (r.stderr ?? "").trim() };
}

/** The server as the image in a container, with the hub compose file's settings (container mode). */
async function startContainer(hubToken) {
  const e = {
    OPENTRADER_BIND: "0.0.0.0:8080",
    OPENTRADER_PUBLIC_URL: PUBLIC,
    OPENTRADER_ALLOWED_ORIGINS: PUBLIC,
    OPENTRADER_HUB_URL: PORTAL,
    OPENTRADER_OAUTH_CLIENT_ID: "opentrader-web",
    OPENTRADER_SESSION_KEY: crypto.randomBytes(32).toString("hex"),
    OPENTRADER_HUB_MARKET_URL: GATEWAY.replace("127.0.0.1", HUB_HOST),
    OPENTRADER_HUB_TOKEN: hubToken,
    OPENTRADER_METRICS_BIND: "0.0.0.0:9467",
    OPENTRADER_CACHE_DIR: "/data/cache",
    OPENTRADER_CACHE_MB: "2000",
    TZ: "Asia/Kolkata",
  };
  // Values go through this process's environment (`-e NAME` without a value), never on the command line.
  const names = Object.keys(e);
  if (GATEWAY_TOKEN) names.push("OPENTRADER_GATEWAY_TOKEN");
  const args = ["run", "-d", "--name", CONTAINER, "--network", DOCKER_NETWORK, "--add-host", `${HUB_HOST}:host-gateway`,
    "-p", `127.0.0.1:${PORT}:8080`, "-p", `127.0.0.1:${METRICS_PORT}:9467`, "-v", `${VOLUME}:/data`, "--memory", "1g",
    ...names.flatMap((n) => ["-e", n]), IMAGE];
  const env = { ...process.env, ...e, OPENTRADER_GATEWAY_TOKEN: GATEWAY_TOKEN };
  if (!GATEWAY_TOKEN) delete env.OPENTRADER_GATEWAY_TOKEN;
  const r = docker(args, { env });
  if (r.status !== 0) throw new Error(`docker run ${IMAGE}: ${r.err}`);
  server = { kill: stopContainer };
  // The hub's public origin, 127.0.0.1:<portal port> in this stack, inside the server's network namespace.
  const hub = new URL(PORTAL);
  const f = docker(["run", "-d", "--name", FORWARDER, "--network", `container:${CONTAINER}`, "alpine:3.20", "sh", "-c",
    `apk add --no-cache socat >/dev/null && exec socat TCP-LISTEN:${hub.port},bind=127.0.0.1,fork,reuseaddr TCP:${HUB_HOST}:${hub.port}`]);
  if (f.status !== 0) throw new Error(`the hub forwarder: ${f.err}`);
  const fwd = await eventually(60_000, async () =>
    docker(["exec", CONTAINER, "bash", "-c", `exec 3<>/dev/tcp/127.0.0.1/${hub.port}`]).status === 0);
  if (!fwd) throw new Error(`the hub forwarder did not start: ${docker(["logs", FORWARDER]).err.slice(-1000)}`);
  const up = await eventually(60_000, async () => (await fetch(`${LOCAL}/api/health`).catch(() => null)) !== null);
  if (!up) throw new Error(`the web container did not start: ${docker(["logs", CONTAINER]).err.slice(-2000)}`);
}

function stopContainer() {
  const logs = docker(["logs", CONTAINER]);
  fs.writeFileSync(path.join(WORK, "web-server.log"), `${logs.out}\n${logs.err}\n`);
  docker(["rm", "-f", FORWARDER]);
  docker(["rm", "-f", "-v", CONTAINER]);
  docker(["volume", "rm", "-f", VOLUME]);
}

/** The image as the hub deploys it (REQ-WEBB-015, the compose file's health check and ports; container mode). */
function checkImage() {
  const cfg = JSON.parse(docker(["image", "inspect", IMAGE, "-f", "{{json .Config}}"]).out || "{}");
  check(cfg.User && cfg.User !== "root" && cfg.User !== "0", "the image runs as an unprivileged user", cfg.User);
  check((cfg.Env ?? []).includes("MALLOC_ARENA_MAX=2"), "the image limits the allocator to two pools", cfg.Env);
  const ports = Object.keys(cfg.ExposedPorts ?? {}).sort();
  check(JSON.stringify(ports) === JSON.stringify(["8080/tcp", "9467/tcp"]), "the image exposes 8080 (the compose file's target) and 9467 (metrics)", ports);
  const id = docker(["exec", CONTAINER, "id", "-u"]).out;
  check(id !== "" && id !== "0", "the server process is not root", id);
  // The compose file's health check, run as the hub runs it.
  const hc = docker(["exec", CONTAINER, "bash", "-c",
    "exec 3<>/dev/tcp/127.0.0.1/8080 && printf 'GET /api/health HTTP/1.0\\r\\nHost: 127.0.0.1\\r\\n\\r\\n' >&3 && head -n 1 <&3 | grep -q ' 200 '"]);
  check((hc.status === 0) === !!GATEWAY_TOKEN, `the compose health check ${GATEWAY_TOKEN ? "passes" : "fails without the gateway token"}`, hc.status);
}

async function startServer(hubToken) {
  if (IMAGE) return startContainer(hubToken);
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
    OPENTRADER_HUB_TOKEN: hubToken,
    OPENTRADER_METRICS_BIND: `127.0.0.1:${METRICS_PORT}`,
    OPENTRADER_CACHE_DIR: cache,
    OPENTRADER_CACHE_MB: "2000",
    OPENTRADER_STATIC_DIR: STATIC_DIR,
    TZ: "Asia/Kolkata",
  };
  // US listings need the OpenTrader gateway's token, which this run does not have unless the caller sets it.
  if (GATEWAY_TOKEN) e.OPENTRADER_GATEWAY_TOKEN = GATEWAY_TOKEN;
  else delete e.OPENTRADER_GATEWAY_TOKEN;
  const log = fs.openSync(path.join(WORK, "web-server.log"), "a");
  server = spawn(SERVER_BIN, [], { env: e, stdio: ["ignore", log, log] });
  const up = await eventually(30_000, async () => (await fetch(`${LOCAL}/api/health`).catch(() => null)) !== null);
  if (!up) throw new Error(`the web server did not start (see ${path.join(WORK, "web-server.log")})`);
}

// ── US listings through the real OpenTrader gateway (only with OT_GATEWAY_TOKEN) ──
/** What the server printed so far. */
function serverLog() {
  if (IMAGE) {
    const r = docker(["logs", CONTAINER]);
    return `${r.out}\n${r.err}`;
  }
  try {
    return fs.readFileSync(path.join(WORK, "web-server.log"), "utf8");
  } catch {
    return "";
  }
}

async function usListings(A) {
  area = "us";
  const SYM = "AAPL";
  const leaks = [];
  const call = async (command, args) => {
    const r = await A.b.api("POST", `/api/invoke/${command}`, args);
    if (r.text.includes(GATEWAY_TOKEN)) leaks.push(command);
    return r;
  };
  const st = (r) => `${r.status} ${r.text.slice(0, 200)}`;
  const s = await call("search_tickers", { query: SYM });
  const hits = Array.isArray(s.data) ? s.data : [];
  check(s.status === 200 && hits.some((h) => h.ticker === SYM), `search ${SYM}`, st(s));
  const info = await call("get_ticker_info", { symbol: SYM });
  check(info.status === 200 && /apple/i.test(info.data?.name ?? ""), `ticker details of ${SYM}`, st(info));
  const daily = await call("get_daily_history", { symbol: SYM, days: 30, adjusted: true });
  check(daily.status === 200 && (daily.data?.bars?.length ?? 0) >= 10, "daily bars", st(daily));
  for (const m of [1, 5, 60]) {
    const r = await call("get_minute_history", { symbol: SYM, days: 5, intervalMin: m, adjusted: true });
    const bars = r.data?.bars ?? [];
    check(r.status === 200 && bars.length > 0 && bars.every((b, i) => i === 0 || bars[i - 1].time < b.time), `${m}-minute bars`, st(r));
  }
  const snap = await call("get_ticker_snapshot", { symbol: SYM });
  check(snap.status === 200 && snap.data?.last > 0, "snapshot with a last price", st(snap));

  // The market stream: a page's events socket, a chart and a watchlist of AAPL. The server subscribes the gateway's
  // bar and level 1 quote channels, never a TRADES one (REQ-UPS-015).
  const client = `ot-e2e-us-${RUN}`;
  const w = wsOpen(A.b, `/api/events?client=${client}`);
  await eventually(10_000, async () => w.opened);
  check(w.opened, "the events socket opens", w.closed);
  const sub = (command, args) => A.b.req("POST", `${PUBLIC}/api/invoke/${command}`, { json: args, headers: { origin: PUBLIC, "x-opentrader-client": client } });
  const c = await sub("set_chart_subscription", { pane: "us-1", symbol: SYM });
  check(c.status === 200, "chart subscription of AAPL", st(c));
  const wl = await sub("set_watchlist_subscription", { symbols: [SYM] });
  check(wl.status === 200, "watchlist subscription of AAPL", st(wl));
  const quoteSub = await eventually(30_000, async () => /\[market_stream\] -> subscribe [^\n]*quote:AAPL/.test(serverLog()));
  const subs = serverLog().split("\n").filter((l) => l.includes("[market_stream] -> subscribe"));
  check(quoteSub, "the server subscribes the gateway stream's quote:AAPL channel", subs.slice(-4));
  check(subs.length > 0 && !subs.some((l) => /\btrade:/.test(l)), "no TRADES (trade:) channel subscribed", subs.slice(-4));
  const errors = serverLog().split("\n").filter((l) => /\[market_stream\] (session error|probe)|INVALID|refused/i.test(l));
  check(errors.length === 0, "the stream session raised no error", errors.slice(-4));
  const tier = await eventually(20_000, async () => w.messages.find((m) => typeof m === "object" && JSON.stringify(m).includes("tier")));
  check(tier, "the page is told the stream's tier", w.messages.slice(-5).map((m) => JSON.stringify(m).slice(0, 160)));
  w.ws.close();
  if (IMAGE) {
    // REQ-WEBB-015.A2: the unprivileged server writes its cache on the named volume.
    const n = Number(docker(["exec", CONTAINER, "sh", "-c", "find /data/cache -type f | wc -l"]).out);
    check(n > 0, "the container writes cache files on its volume", n);
  }
  check(leaks.length === 0 && !serverLog().includes(GATEWAY_TOKEN), "the gateway token is in no answer nor the server's log", leaks);
}

// ── the run ──
async function main() {
  if (!IMAGE && !fs.existsSync(SERVER_BIN)) throw new Error(`no server binary at ${SERVER_BIN} (cargo build --release -p opentrader-server)`);
  if (!IMAGE && !fs.existsSync(path.join(STATIC_DIR, "index.html"))) throw new Error(`no built web app in ${STATIC_DIR} (npm run build:web)`);
  const admin = await adminSession();
  const alice = await user(admin, "alice", ["sync:rw", "community:rw", "stream:rt", "web"]);
  const bob = await user(admin, "bob", ["sync:rw", "community:rw", "web"]);
  const carol = await user(admin, "carol", ["sync:rw", "community:rw"]);
  const dave = await user(admin, "dave", ["web"]);
  const erin = await user(admin, "erin", ["sync:rw", "community:rw", "web"]);
  // the desktop app's user (src-tauri/src/hub_e2e.rs, run after this script by run.sh)
  const frank = await user(admin, "frank", ["sync:rw", "community:rw", "stream:rt"]);
  fs.writeFileSync(path.join(WORK, "desktop-user.json"), JSON.stringify({ email: frank.email, password: frank.password }));
  // the server's own hub token for Indian listings (rest:read, IN), as the operator makes it (REQ-WEB-005)
  const t = await admin.req("POST", `${PORTAL}/api/tokens`, { json: { name: `opentrader-web-${RUN}`, scopes: ["rest:read"], markets: ["IN"], expires_days: 30 } });
  if (!t.data?.secret) throw new Error(`server token: ${t.status} ${t.text}`);
  // the server crate's gated test of the hub's Market API (src-tauri/crates/server/src/india_e2e.rs, run by run.sh)
  fs.writeFileSync(path.join(WORK, "market-token"), t.data.secret, { mode: 0o600 });
  await startServer(t.data.secret);

  area = "health";
  {
    const h = await fetch(`${LOCAL}/api/health`);
    const body = await h.text();
    if (GATEWAY_TOKEN) check(h.status === 200, "health 200 with every setting", body);
    else check(h.status === 503 && body.trim() === "missing: OpenTrader gateway token", "health names only the gateway token (not set in this run)", `${h.status} ${body}`);
    const m = await fetch(`http://127.0.0.1:${METRICS_PORT}/metrics`).then((r) => r.text()).catch(() => "");
    check(m.includes("opentrader"), "metrics on their own listener", m.slice(0, 200));
    check((await fetch(`${LOCAL}/metrics`, { redirect: "manual" })).status !== 200, "no metrics on the public port");
  }
  if (IMAGE) {
    area = "image";
    checkImage();
  }

  area = "sign-in";
  const A = await webUser(alice);
  check(A.s.step === "done" && A.s.r.status === 302 && A.s.cookie, "alice: gate → hub authorize → portal consent → /auth/callback sets the session cookie", { step: A.s.step, status: A.s.r?.status, text: A.s.r?.text?.slice(0, 200) });
  check(A.s.r.headers.get("set-cookie")?.includes("HttpOnly") && A.s.r.headers.get("set-cookie")?.includes("Secure"), "session cookie HttpOnly, Secure");
  check(A.s.r.location === "/", "lands where sign-in started", A.s.r.location);
  check(!JSON.stringify(A.s.info ?? {}).includes("mdh_live_"), "no hub token in the consent data");
  {
    const page = await A.b.get(`${PUBLIC}/`);
    check(page.status === 200 && page.text.includes('id="root"'), "the app's page is served signed in", page.status);
    const s = await A.b.api("GET", "/hub-auth/session");
    check(s.data?.signedIn === true && (s.data?.scopes ?? []).includes("stream:rt") && (s.data?.scopes ?? []).includes("web"), "session view: signed in with web and stream:rt", s.data);
    check(!s.text.includes("mdh_live_"), "no token in the session view");
  }
  const C = await webUser(carol);
  check(C.s.step === "done" && !C.s.cookie, "carol (no web scope): no session cookie", { step: C.s.step, cookie: C.s.cookie });
  check(C.s.r?.status !== 302 && /admin/i.test(C.s.r?.text ?? ""), "carol sees the ask-your-hub-admin page", C.s.r?.text?.slice(0, 200));
  check((await C.b.api("POST", "/api/invoke/get_daily_history", { symbol: "NSE:RELIANCE", days: 5, adjusted: true })).status === 401, "carol's calls answer 401");
  const B = await webUser(bob);
  check(B.s.step === "done" && B.s.cookie, "bob signs in", B.s.step);
  const D = await webUser(dave);
  check(D.s.step === "done" && D.s.cookie, "dave (web only) signs in", D.s.step);
  const E = await webUser(erin);
  check(E.s.step === "done" && E.s.cookie, "erin signs in", E.s.step);

  area = "market";
  {
    const st = (r) => `${r.status} ${r.text.slice(0, 200)}`;
    const d = await A.b.api("GET", "/hub/market/v1/tickers/NSE:RELIANCE");
    const dd = d.data?.results ?? d.data;
    check(d.status === 200 && dd?.ticker === "NSE:RELIANCE" && dd?.isin === "INE002A01018", "ticker details", st(d));
    check(d.headers.get("x-server-time") && Math.abs(Number(d.headers.get("x-server-time")) - Date.now()) < 10_000, "X-Server-Time on a relayed answer", d.headers.get("x-server-time"));
    const s = await A.b.api("GET", "/hub/market/v1/snapshot/NSE:RELIANCE");
    // real data on a closed day: the realtime loader wrote no quote, so the snapshot has none or a real one
    const realQuote = (x) => x == null || (x.bid > 0 && x.ask >= x.bid);
    check(s.status === 200 && (REAL ? s.data?.prev?.c > 0 && realQuote(s.data?.quote) : s.data?.quote?.bid === 100.5 && s.data?.quote?.ask === 100.6), "snapshot with its quote", st(s));
    check(s.headers.get("x-server-time"), "X-Server-Time on the snapshot");
    const q = await A.b.api("GET", "/hub/market/v1/quote/NSE:RELIANCE");
    check(q.status === 200 && (REAL ? realQuote(q.data?.quote) : q.data?.quote?.bid === 100.5), "quote route", st(q));
    const bars = await A.b.api("GET", "/hub/market/v1/bars/NSE:RELIANCE?tf=1d&from=2019-01-01&to=2026-12-31");
    check(bars.status === 200 && Array.isArray(bars.data?.t) && bars.data.t.length > 0 && bars.data.c?.length === bars.data.t.length, "daily bars", st(bars));
    const sp = await A.b.api("GET", "/hub/market/v1/splits?ticker=NSE:INFY");
    check(sp.status === 200 && (REAL ? "corrected" in (sp.data ?? {}) : sp.data?.corrected === "2026-12-20T10:00:00.000Z") && Array.isArray(sp.data?.splits), "splits carry corrected", st(sp));
    const nf = await A.b.api("GET", "/hub/market/v1/tickers/NSE:NOSUCH");
    check(nf.status === 404 && nf.data?.code === "NOT_FOUND", "an unknown ticker is the hub's 404", st(nf));
    check(![d, s, q, bars, sp].some((r) => r.text.includes("mdh_live_")), "no token in any market answer");
    // the server's own routing (REQ-WEBB-004): an Indian chart through /api/invoke, with the server's hub token
    const h = await A.b.api("POST", "/api/invoke/get_daily_history", { symbol: "NSE:RELIANCE", days: 4000, adjusted: true });
    check(h.status === 200 && (h.data?.bars?.length ?? 0) > 0, "get_daily_history NSE:RELIANCE through the server's hub token", st(h));
    const sn = await A.b.api("POST", "/api/invoke/get_ticker_snapshot", { symbol: "NSE:RELIANCE" });
    check(sn.status === 200, "get_ticker_snapshot NSE:RELIANCE", st(sn));
    check((await A.b.api("POST", "/api/invoke/hub_use_market", { address: "https://evil.example", token: "x" })).status === 403, "data-source commands refused");
  }

  if (GATEWAY_TOKEN) await usListings(A);

  area = "screener";
  {
    const r1 = await A.b.api("GET", "/hub/v1/screener/india/state");
    const etag = r1.headers.get("etag");
    check(r1.status === 200 && r1.data?.version === 1 && (r1.data?.tickers ?? []).includes("NSE:RELIANCE"), "India screener state through the server", `${r1.status} ${r1.text.slice(0, 200)}`);
    check(!!etag, "its ETag reaches the page", etag);
    const r2 = await A.b.req("GET", `${PUBLIC}/hub/v1/screener/india/state`, { headers: { origin: PUBLIC, "if-none-match": etag ?? "" } });
    check(r2.status === 304 && r2.text === "", "If-None-Match answers 304 with no body", `${r2.status} ${r2.text.slice(0, 80)}`);
    // The Stock Screener's India market `hub:IN` of the browser version (REQ-WEBB-023): listed, scanned, shown rows live.
    const st = (r) => `${r.status} ${r.text.slice(0, 200)}`;
    const client = `ot-e2e-in-${RUN}`;
    const w = wsOpen(A.b, `/api/events?client=${client}`);
    await eventually(10_000, async () => w.opened);
    const inv = (command, args) => A.b.req("POST", `${PUBLIC}/api/invoke/${command}`, { json: args, headers: { origin: PUBLIC, "x-opentrader-client": client } });
    const m = await inv("plugin_screener_markets", {});
    check(m.status === 200 && (m.data ?? []).some((x) => x.key === "hub:IN"), "the screener lists the hub's India market hub:IN", st(m));
    const o = await inv("plugin_screener_open", { key: "hub:IN", owner: "main:screener" });
    check(o.status === 200 && o.data?.rows > 0, "hub:IN opens with the state's rows", st(o));
    const sc = await inv("plugin_screener_scan", { key: "hub:IN", req: { columns: ["name", "close", "RSI"], filter: [], sort: null, range: [0, 500], tickers: null } });
    check(sc.status === 200 && (sc.data?.rows ?? []).some((r) => r.s === "NSE:RELIANCE"), "a scan of hub:IN lists NSE:RELIANCE", `${sc.status} ${sc.text.slice(0, 200)}`);
    await inv("plugin_screener_visible", { key: "hub:IN", owner: "main:screener", tickers: ["NSE:RELIANCE"] });
    const told = await eventually(20_000, async () => w.messages.find((x) => typeof x === "object" && x?.event === "plugin-screener-update"));
    check(told?.payload?.key === "hub:IN", "the tab is told its shown rows changed", w.messages.slice(-3).map((x) => JSON.stringify(x).slice(0, 160)));
    await inv("plugin_screener_close", { key: "hub:IN", owner: "main:screener" });
    w.ws.close();
  }

  // The company page's owner-only reads through the server's hub relay (specs/fundamentals-view.md REQ-FUND-VIEW-014):
  // the stack's admin is its MDH_SCREENER_OWNERS. Real companies' rows are there only when run.sh copied them
  // (seed-fundamentals.sh, E2E_FUNDAMENTALS=1); else the seed's NSE:RELIANCE rows are checked.
  area = "fundamentals";
  {
    const st = (r) => `${r.status} ${r.text.slice(0, 200)}`;
    const listing = process.env.E2E_FUNDAMENTALS === "1" ? "NSE:ABB" : "NSE:RELIANCE";
    const list = await admin.get(`${PORTAL}/api/admin/users?q=${encodeURIComponent(ADMIN_EMAIL)}`);
    const rows = list.data?.users ?? list.data?.items ?? (Array.isArray(list.data) ? list.data : []);
    const adminId = rows.find((u) => u.email === ADMIN_EMAIL)?.id;
    const g = await admin.req("PUT", `${PORTAL}/api/admin/users/${adminId}/app-scopes`, { json: { scopes: ["sync:rw", "stream:rt", "web"] } });
    check(g.status === 200, "the owner (the stack's admin) may use the browser version", st(g));
    const O = await webUser({ name: "owner", email: ADMIN_EMAIL, password: ADMIN_PASSWORD });
    check(O.s.step === "done" && O.s.cookie, "the owner signs in to the web app", O.s.step);
    const path_ = `/hub/v1/listings/${encodeURIComponent(listing)}/fundamentals/company`;
    const c = await O.b.api("GET", path_);
    const want = await chCount(`SELECT count() FROM market_data_hub.fundamentals_financials FINAL WHERE listing_id = dictGet('market_data_hub.listing_by_symbol', 'listing_id', ('XNSE', '${listing.split(":")[1]}'))`);
    const got = Object.values(c.data?.financials ?? {}).flatMap((b) => Object.values(b)).reduce((n, v) => n + v.length, 0);
    check(c.status === 200 && c.data?.companies?.length > 0 && got === want && want > 0, `owner: ${listing}'s fundamentals through the relay, every stored value (${want})`, `${st(c)} got ${got}`);
    check(c.status === 200 && Array.isArray(c.data?.exchanges) && c.data.exchanges[0] === "NSE", `owner: ${listing} lists its exchanges, NSE first`, c.data?.exchanges);
    const l = await O.b.api("GET", "/hub/v1/fundamentals/companies");
    check(l.status === 200 && (l.data?.companies ?? []).some((x) => x.listing === listing), "owner: the Markets list through the relay", st(l));
    const nf = await O.b.api("GET", "/hub/v1/listings/NSE%3AINFY/fundamentals/company");
    check(nf.status === 404 && nf.data?.error?.code === "not_found", "owner: a company with no rows is the hub's 404 not_found", st(nf));
    const na = await A.b.api("GET", path_);
    check(na.status === 404 && na.data?.error?.code === "not_found", "alice (not the owner): the hub's 404 not_found passes through", st(na));
    const nl = await A.b.api("GET", "/hub/v1/fundamentals/companies");
    check(nl.status === 404 && nl.data?.error?.code === "not_found", "alice (not the owner): no Markets list", st(nl));
    const out = await new Browser("nobody").api("GET", path_);
    check(out.status === 401, "no session: 401, nothing sent to the hub", st(out));
    check(![c, l].some((r) => r.text.includes("mdh_live_")), "no token in the answers");
  }

  area = "stream";
  {
    check((await upgradeStatus(new Browser("nobody"), "/hub-stream/rt")) === 401, "signed out: 401 before the upgrade");
    check((await upgradeStatus(B.b, "/hub-stream/rt")) === 403, "bob (no stream:rt): 403");
    const w = wsOpen(A.b, "/hub-stream/rt");
    await eventually(5000, () => w.opened || w.closed);
    check(w.opened, "alice opens /hub-stream/rt", w.closed);
    await eventually(5000, () => w.messages.some((m) => m.status === "authenticated"));
    check(w.messages.some((m) => m.status === "authenticated"), "the server authenticated the hub stream with alice's token", w.messages);
    w.ws.send(JSON.stringify({ op: "auth", token: "mdh_live_forged" }));
    w.ws.send(JSON.stringify({ op: "subscribe", channels: ["trade:NSE:RELIANCE", "bar1m:NSE:RELIANCE", "quote:NSE:RELIANCE"] }));
    await eventually(5000, () => w.messages.filter((m) => m.type === "subscribed").length >= 3);
    check(w.messages.filter((m) => m.type === "subscribed").length >= 3, "three channels subscribed", w.messages.slice(-5));
    const now = Date.now();
    const minute = now - (now % 60_000);
    await natsPublish([
      [`mdh.rt.dhan.${REL_TOKEN}.trade`, JSON.stringify({ p: 101.5, s: 10, t: now })],
      [`mdh.rt.dhan.${REL_TOKEN}.bar`, JSON.stringify({ o: 100, h: 102, l: 99.5, c: 101.5, v: 35, closed: false, t: minute })],
      [`mdh.rt.dhan.${REL_TOKEN}.quote`, JSON.stringify({ bp: 100.5, bs: 200, ap: 100.6, as: 150, t: now })],
    ]);
    // (a new subscriber may first get the last bar or quote the hub holds: the newest of each kind is checked)
    const got = await eventually(8000, () => w.messages.some((m) => m.type === "bar" && m.t === minute) && ["trade", "quote"].every((k) => w.messages.some((m) => m.type === k)));
    const by = (k) => w.messages.findLast((m) => m.type === k);
    check(got, "trade, bar and quote published to NATS reach the page", w.messages.slice(-6));
    check(by("trade")?.ticker === "NSE:RELIANCE" && by("trade")?.p === 101.5, "trade NSE:RELIANCE 101.5", by("trade"));
    check(by("bar")?.t === minute && by("bar")?.c === 101.5, "forming 1-minute bar", by("bar"));
    check(by("quote")?.bidExchange === "XNSE" && by("quote")?.ticker === "NSE:RELIANCE", "quote with its exchange", by("quote"));
    check(!w.messages.some((m) => JSON.stringify(m).includes("mdh_live_")), "no token reaches the page");
    w.ws.close();
  }

  area = "sync";
  {
    const A2 = await webUser(alice, "alice-computer-2");
    check(A2.s.cookie && A2.s.cookie !== A.s.cookie, "a second computer: another session");
    const s0 = await A.b.api("GET", "/hub/app/v1/sync/state");
    check(s0.status === 200 && s0.data?.epoch !== undefined, "sync state through the server", `${s0.status} ${s0.text}`);
    const epoch = s0.data?.epoch;
    const w = await A.b.api("POST", "/hub/app/v1/sync", { since: s0.data?.rev ?? 0, epoch, changes: [{ key: "ot:theme", value: '"dark"' }, { key: "ot:watchlist:lists:v1", value: '{"main":["NSE:RELIANCE"]}' }] });
    check(w.status === 200 && w.data?.rev > (s0.data?.rev ?? 0), "computer 1 writes", `${w.status} ${w.text}`);
    const r = await A2.b.api("GET", "/hub/app/v1/sync?since=0");
    const items = Object.fromEntries((r.data?.items ?? []).map((i) => [i.key, i.value]));
    check(r.status === 200 && items["ot:theme"] === '"dark"' && items["ot:watchlist:lists:v1"]?.includes("NSE:RELIANCE"), "computer 2 reads computer 1's values", `${r.status} ${r.text.slice(0, 300)}`);
    const w2 = await A2.b.api("POST", "/hub/app/v1/sync", { since: r.data?.rev, epoch, changes: [{ key: "ot:theme", value: '"light"' }] });
    const r2 = await A.b.api("GET", `/hub/app/v1/sync?since=${w.data?.rev}`);
    check(w2.status === 200 && (r2.data?.items ?? []).some((i) => i.key === "ot:theme" && i.value === '"light"'), "and computer 1 reads computer 2's change", `${w2.status} ${r2.text.slice(0, 200)}`);
    const behind = await A.b.api("POST", "/hub/app/v1/sync", { since: w.data?.rev, epoch, changes: [{ key: "ot:theme", value: '"blue"' }] });
    check(behind.status === 409 && behind.data?.code === "CONFLICT", "a write from behind is a conflict", `${behind.status} ${behind.text}`);
    const del = await A2.b.api("DELETE", "/hub/app/v1/sync");
    check(del.status === 200 && del.data?.epoch !== epoch, "computer 2 deletes the account's copy: a new epoch", `${del.status} ${del.text}`);
    const stopped = await A.b.api("POST", "/hub/app/v1/sync", { since: w2.data?.rev, epoch, changes: [{ key: "ot:theme", value: '"dark"' }] });
    check(stopped.status === 409 && stopped.data?.epoch === del.data?.epoch, "computer 1's next write with the old epoch is refused with the new one: its sync stops", `${stopped.status} ${stopped.text}`);
    const empty = await A.b.api("GET", "/hub/app/v1/sync?since=0");
    check(empty.status === 200 && (empty.data?.items ?? []).length === 0, "the copy is empty", empty.text.slice(0, 200));
    const noSync = await D.b.api("GET", "/hub/app/v1/sync/state");
    check(noSync.status === 403 && noSync.data?.code === "NOT_ENTITLED", "dave (no sync:rw): NOT_ENTITLED", `${noSync.status} ${noSync.text}`);
  }

  area = "community";
  let postID = null;
  let erinPost = null;
  {
    const title = `Breakout watch ${RUN}`;
    const p = await A.b.api("POST", "/api/community/communities/t:NSE:RELIANCE/posts", { type: "analysis", title, body: "Holding above the 20-day average." });
    const post = p.data?.post ?? p.data;
    postID = post?.id;
    check(p.status === 201 && postID, "alice posts on NSE:RELIANCE through /api/community", `${p.status} ${p.text.slice(0, 300)}`);
    const room = wsOpen(A.b, `/api/community/posts/${postID}/live`);
    await eventually(5000, () => room.opened || room.closed);
    check(room.opened, "alice opens the post's live room through the server", room.closed);
    await sleep(500);
    const reply = await B.b.api("POST", `/api/community/posts/${postID}/comments`, { body: `Agreed ${RUN}, volume confirms.` });
    check(reply.status === 201, "bob replies", `${reply.status} ${reply.text.slice(0, 200)}`);
    const heard = await eventually(6000, () => room.messages.some((m) => JSON.stringify(m).includes(`Agreed ${RUN}`)));
    check(heard, "the reply reaches alice's live room", room.messages.slice(-3));
    room.ws.close();
    const g = await B.b.api("GET", `/api/community/posts/${postID}`);
    const gp = g.data?.post ?? g.data;
    check(g.status === 200 && gp?.comment_count === 1, "the post counts its reply", `${g.status} ${g.text.slice(0, 200)}`);
    // Ideas (hub REQ-COM-023, REQ-COMC-020): the hub prices an Indian listing itself; any other takes the stated ref_price.
    const expires = new Date(Date.now() + 30 * 86_400_000).toISOString().slice(0, 10);
    const snap = await A.b.api("GET", "/hub/market/v1/snapshot/NSE:RELIANCE");
    const px = [snap.data?.lastTrade?.p, snap.data?.day?.c, snap.data?.prev?.c, snap.data?.min?.c].find((v) => v > 0);
    const lv = (p) => ({ direction: "long", entry: +(p * 1.02).toFixed(2), stop: +(p * 0.97).toFixed(2), target: +(p * 1.1).toFixed(2), expires, entry_rule: "close" });
    const inIdea = await A.b.api("POST", "/api/community/communities/t:NSE:RELIANCE/posts", { type: "idea", title: `RELIANCE long ${RUN}`, body: "", idea: lv(px ?? 100) });
    const inPost = inIdea.data?.post ?? inIdea.data;
    check(inIdea.status === 201 && inPost?.idea?.price_source === "hub", "an idea on NSE:RELIANCE is priced by the hub (price_source hub)", `${inIdea.status} ${inIdea.text.slice(0, 300)}`);
    const usIdea = await A.b.api("POST", "/api/community/communities/t:NASDAQ:AAPL/posts", { type: "idea", title: `AAPL long ${RUN}`, body: "", idea: { ...lv(200), ref_price: 200 } });
    const usPost = usIdea.data?.post ?? usIdea.data;
    check(usIdea.status === 201 && usPost?.idea?.price_source === "client" && usPost?.idea?.ref_price === 200 && usPost?.idea?.status === "pending",
      "an idea on NASDAQ:AAPL with ref_price 200 is client-priced and pending", `${usIdea.status} ${usIdea.text.slice(0, 300)}`);
    const noPrice = await A.b.api("POST", "/api/community/communities/t:NASDAQ:AAPL/posts", { type: "idea", title: `AAPL no price ${RUN}`, body: "", idea: lv(200) });
    check(noPrice.status === 503 && /^No price/.test(noPrice.data?.error ?? ""), "an idea on NASDAQ:AAPL without ref_price: 503 No price", `${noPrice.status} ${noPrice.text.slice(0, 200)}`);
    const badPrice = await A.b.api("POST", "/api/community/communities/t:NASDAQ:AAPL/posts", { type: "idea", title: `AAPL bad price ${RUN}`, body: "", idea: { ...lv(200), ref_price: 20_000_000 } });
    check(badPrice.status === 400 && (badPrice.data?.error ?? "").includes("ref_price"), "a ref_price above 10,000,000: 400", `${badPrice.status} ${badPrice.text.slice(0, 200)}`);
    const dr = await D.b.api("GET", "/api/community/me");
    check(dr.status === 403, "dave (no community:rw): the hub's 403 through the server", `${dr.status} ${dr.text.slice(0, 200)}`);
    const droom = wsOpen(D.b, `/api/community/posts/${postID}/live`);
    await eventually(15_000, () => droom.closed);
    check(droom.closed?.code === 4401, "dave's live room closes with the hub's 4401", droom.closed);
    const nob = await new Browser("anon").api("GET", "/api/community/me");
    check(nob.status === 401, "signed out: 401, nothing sent", nob.status);
    const ep = await E.b.api("POST", "/api/community/communities/c:general/posts", { type: "question", title: `Leaving soon ${RUN}`, body: "bye" });
    erinPost = (ep.data?.post ?? ep.data)?.id;
    check(ep.status === 201 && erinPost, "erin posts", `${ep.status} ${ep.text.slice(0, 200)}`);
  }

  area = "usage events";
  {
    const before = await chCount("SELECT count() FROM app_events.events WHERE app = 'web'");
    const ts = new Date().toISOString();
    const batch = { app_version: "0.4.42", os: "macOS", events: [
      { event: "app_opened", timestamp: ts, properties: { first_launch: false } },
      { event: "screener_changed", timestamp: ts, properties: { screener: "stock", change: "column_added", field: "Segment" } },
      { event: "screener_changed", timestamp: ts, properties: { change: "filter_set", field: "NSE:RELIANCE" } },
    ] };
    const r = await A.b.api("POST", "/hub/v1/app-events", batch);
    check(r.status === 202 && r.data?.accepted === 2 && r.data?.dropped === 1, "a batch through the server: 2 accepted, the symbol one dropped", `${r.status} ${r.text}`);
    const landed = await eventually(10_000, async () => (await chCount("SELECT count() FROM app_events.events WHERE app = 'web'")) >= before + 2);
    check(landed, "the events land in ClickHouse app_events with app web");
    check((await chCount("SELECT count() FROM app_events.events WHERE app = 'web' AND event = 'screener_changed' AND properties['field'] = 'Segment'")) >= 1, "the Segment field is stored");
    const all = await fetch(`${CH}/`, { method: "POST", body: "SELECT * FROM app_events.events FORMAT TSV" }).then((x) => x.text());
    check(!all.includes(alice.email) && !all.includes("NSE:RELIANCE"), "no e-mail or symbol in app_events");
  }

  area = "delete user";
  {
    const before = await E.b.api("GET", "/hub/market/v1/tickers/NSE:RELIANCE");
    check(before.status === 200, "erin's session works before", before.status);
    const d = await admin.req("DELETE", `${PORTAL}/api/admin/users/${erin.id}`, { json: { confirm_email: erin.email } });
    check(d.status === 204, "admin deletes erin", `${d.status} ${d.text}`);
    // The gateway re-reads a token's state at most 30 s later (the hub's 60 s bound, REQ-PRT-018.A1); the server
    // ends the session at the first hub call refused, or at its next re-check (REQ-WEBB-003).
    const t0 = Date.now();
    let after;
    await eventually(60_000, async () => (after = await E.b.api("GET", "/hub/market/v1/tickers/NSE:RELIANCE")).status !== 200);
    check(after.status === 401, `erin's next hub call: 401, the session ended (after ${Math.round((Date.now() - t0) / 1000)} s)`, `${after.status} ${after.text}`);
    const sv = await E.b.api("GET", "/hub-auth/session");
    check(sv.data?.signedIn === false, "erin's session view: signed out", sv.data);
    const inv = await E.b.api("POST", "/api/invoke/get_ticker_snapshot", { symbol: "NSE:RELIANCE" });
    check(inv.status === 401, "erin's page calls answer 401", inv.status);
    const p = await A.b.api("GET", `/api/community/posts/${erinPost}`);
    const author = (p.data?.post ?? p.data)?.author;
    check(p.status === 200 && (author === "deleted user" || author === null || author?.name === "deleted user"), "erin's post shows deleted user", `${p.status} ${p.text.slice(0, 300)}`);
  }

  area = "sign-out";
  {
    const out = await B.b.api("POST", "/hub-auth/sign-out");
    check(out.status === 200 && !B.b.cookie(PUBLIC, "ot_hub_session"), "sign-out clears the cookie");
    const r = await B.b.req("GET", `${PUBLIC}/hub/market/v1/tickers/NSE:RELIANCE`, { headers: { origin: PUBLIC, cookie: `ot_hub_session=${B.s.cookie}` } });
    check(r.status === 401, "the old cookie answers 401", r.status);
  }
}

let failed = false;
try {
  await main();
} catch (e) {
  failed = true;
  console.error(`  FAIL [${area}] ${e.stack ?? e}`);
} finally {
  if (server) server.kill("SIGTERM");
}
const byArea = {};
for (const r of results) (byArea[r.area] ??= { pass: 0, fail: 0 })[r.ok ? "pass" : "fail"]++;
console.log("\nweb e2e:");
for (const [a, n] of Object.entries(byArea)) console.log(`  ${a.padEnd(14)} ${n.pass} passed, ${n.fail} failed`);
const bad = results.filter((r) => !r.ok).length;
console.log(`  total          ${results.length - bad} passed, ${bad} failed${failed ? " (stopped early)" : ""}`);
process.exit(bad || failed ? 1 : 0);
