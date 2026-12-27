#!/usr/bin/env node
/*
 * The project's posts and replies from the command line, through the hub community's posting API
 * (specs/hub-community.md REQ-COMC-008; the hub's specs/community.md REQ-COM-038). The author is the owner of the
 * token: a posting author listed on the hub. There is no `--as`: the hub writes only as the token's user.
 *
 *   node scripts/community-post.mjs comment <post id> <text file | ->  [--parent <comment id>]
 *   node scripts/community-post.mjs post <community: c:general, t:NSE:RELIANCE> "<title>" <text file | ->  [--image <png|jpg|webp>]
 *   node scripts/community-post.mjs edit <comment|post> <id> <text file | ->  [--image <png|jpg|webp>]  (a post's picture)
 *   node scripts/community-post.mjs delete <comment|post> <id>
 *   node scripts/community-post.mjs backtest <folder> "<title>" [--app strategy:<key>]   a backtest in Backtests, then its files
 *   node scripts/community-post.mjs backtest <folder> --post <id> [--app strategy:<key>] replace a backtest's summary and files
 *
 * A backtest's folder: post.json (the summary without the rules), rules.txt, stocks.json, s/<SYMBOL>.json. --app: the
 * app's strategy that runs the script ("Open in OpenTrader").
 *
 * Environment:
 *   COMMUNITY_URL     the hub's community base, `<hub origin>/community` (required)
 *   COMMUNITY_TOKEN   the author's own hub token with `community:rw` (required; never written anywhere nor printed)
 */
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

const url = (process.env.COMMUNITY_URL ?? "").replace(/\/+$/, "");
const token = process.env.COMMUNITY_TOKEN ?? "";
/** The first pause before an upload is tried again (ms); doubled… up to 5 tries. */
const RETRY_MS = Number(process.env.COMMUNITY_RETRY_MS ?? 2000);

const usage = () => {
  console.error(
    "community-post.mjs comment <post> <file|-> [--parent <comment>] | post <community> <title> <file|-> [--image <file>] | " +
      "edit <comment|post> <id> <file|-> [--image <file>] | delete <comment|post> <id> | backtest <folder> (<title> | --post <id>) [--app <study>]",
  );
  process.exit(2);
};

const argv = process.argv.slice(2);
if (argv.includes("--as")) {
  console.error("There is no --as: posts are written as the token's owner.");
  process.exit(2);
}
if (!/^https?:\/\/.+\/community$/.test(url)) {
  console.error("Set COMMUNITY_URL to the hub's community base, <hub origin>/community.");
  process.exit(2);
}
if (!token) {
  console.error("Set COMMUNITY_TOKEN to your hub token (community:rw).");
  process.exit(2);
}

const imageAt = argv.indexOf("--image");
const imageFile = imageAt >= 0 ? argv.splice(imageAt, 2)[1] : null;
const IMAGE_TYPES = { png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", webp: "image/webp" };
const picture = () => {
  if (!imageFile) return {};
  const type = IMAGE_TYPES[imageFile.split(".").pop().toLowerCase()];
  if (!type) usage();
  const bytes = readFileSync(imageFile);
  // The hub's limit (its parseImage, src/data/community/chart-share.ts MAX_PICTURE_BYTES): refused before sending.
  if (bytes.length > 1_500_000) {
    console.error("The picture is too large: 1.5 MB at most.");
    process.exit(2);
  }
  return { image: bytes.toString("base64"), image_type: type };
};
const [command, ...args] = argv;
const text = (f) => readFileSync(f === "-" ? 0 : f, "utf8").trim();
const kind = (k) => (k === "comment" || k === "post" ? `${k}s` : usage());

/** A request with the token. A file upload is tried again after a refused or failed attempt (`1131a3ac`): right after
 *  a deploy, some requests reach a server that is not ready yet. The uploads are idempotent on the hub. */
const send = async (method, path, body, raw) => {
  const once = () =>
    fetch(url + path, {
      method,
      headers: { authorization: `Bearer ${token}`, "content-type": raw ? "application/octet-stream" : "application/json" },
      body: raw ?? (body && JSON.stringify(body)),
    }).catch(() => null);
  let res = await once();
  const again = (r) => !r || r.status === 404 || r.status === 429 || r.status >= 500;
  for (let n = 1; raw && n <= 5 && again(res); n++) {
    await new Promise((r) => setTimeout(r, RETRY_MS * n));
    res = await once();
  }
  if (!res) {
    console.error(`${method} ${path}: the hub did not answer`);
    process.exit(1);
  }
  const answer = await res.json().catch(() => ({}));
  if (!res.ok) {
    console.error(`${method} ${path}: ${res.status} ${answer.error ?? ""}`);
    process.exit(1);
  }
  return answer;
};

if (command === "backtest") {
  const [dir, ...rest] = args;
  const flag = (name) => (rest.includes(name) ? rest.splice(rest.indexOf(name), 2)[1] : null);
  const postId = flag("--post");
  const appStudy = flag("--app");
  const title = postId ? null : rest[0];
  if (!dir || (!postId && !title)) usage();
  const p = JSON.parse(readFileSync(join(dir, "post.json"), "utf8"));
  const backtest = {
    strategy: { name: p.name, author: p.author },
    rules: readFileSync(join(dir, "rules.txt"), "utf8").trim(),
    interval: p.interval, first: p.first, split: p.split, last: p.last, periods: p.periods,
    universe: p.universe, costs: p.costs, inputs: p.inputs, selection: p.selection, summary: p.summary,
    app_study: appStudy,
    files_version: Math.floor(Date.now() / 1000),
  };
  // The text: what lists, search and the app's panel show; the page draws the rest from the summary. Dates are IST.
  const day = (t) => new Intl.DateTimeFormat("en-GB", { timeZone: "Asia/Kolkata", day: "2-digit", month: "2-digit", year: "numeric" }).format(new Date(t * 1000));
  const pct = (v) => (v == null ? "—" : `${v < 0 ? "−" : "+"}${Math.abs(v * 100).toFixed(2)}%`);
  const out = p.summary.default.out;
  const body = [
    "```",
    backtest.rules,
    "```",
    `${p.universe.label}, ${day(p.first)} to ${day(p.last)}; out-of-sample after ${day(p.split)}.`,
    `Median stock out-of-sample with the author's settings: average trade ${pct(out.median.avg_trade)}, ${Math.round(out.profitable * 100)}% of ${out.stocks} stocks with a profit.`,
  ].join("\n");
  // A new post first (its id names the files); a replaced one keeps its summary until the new files are all up.
  const id = postId ?? (await send("POST", "/bot/communities/c%3Abacktests/posts", { type: "backtest", title, body, backtest })).post.id;
  const files = ["stocks.json", ...readdirSync(join(dir, "s")).filter((f) => f.endsWith(".json")).map((f) => `s/${f}`)];
  let done = 0;
  const next = async () => {
    for (let f; (f = files.shift()); ) {
      await send("PUT", `/bot/backtests/${id}/${f}`, null, readFileSync(join(dir, f)));
      if (++done % 50 === 0) console.error(`${done} files`);
    }
  };
  await Promise.all(Array.from({ length: 8 }, next));
  if (postId) await send("PATCH", `/bot/posts/${id}`, { backtest });
  console.log(`${id} ${url}/p/${id} (${done} files)`);
  process.exit(0);
}

let request;
if (command === "comment" && args.length >= 2) {
  const at = args.indexOf("--parent");
  request = ["POST", `/bot/posts/${args[0]}/comments`, { body: text(args[1]), parent_id: at > 0 ? args[at + 1] : undefined }];
} else if (command === "post" && args.length === 3) request = ["POST", `/bot/communities/${encodeURIComponent(args[0])}/posts`, { title: args[1], body: text(args[2]), ...picture() }];
else if (command === "edit" && args.length === 3) request = ["PATCH", `/bot/${kind(args[0])}/${args[1]}`, { body: text(args[2]), ...(args[0] === "post" ? picture() : {}) }];
else if (command === "delete" && args.length === 2) request = ["DELETE", `/bot/${kind(args[0])}/${args[1]}`];
else usage();

const [method, path, body] = request;
const answer = await send(method, path, body);
const made = answer.comment ?? answer.post;
console.log(made ? `${made.id}${answer.post ? ` ${url}/p/${made.id}` : ""}` : "ok");
