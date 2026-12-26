// The Linux packages' AppStream file (market-data-hub specs/public-site.md REQ-SITE-013), filled by the release job
// before the Linux bundles: the hub's public origin in its links (the site is under <hub>/opentrader/), and the newest
// app releases of the fork with their notes in <releases>. Software stores show them once the app is installed.
//
//   MDH_PUBLIC_URL=https://<hub host> node scripts/linux-metainfo.mjs v<version>
//
// Reads the releases with the gh command (GH_TOKEN): the draft of <tag> is listed too. Plugin releases (`plugin-*`)
// and releases newer than <tag> are left out; at most 10 are listed, <tag> first.
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

export const SHOWN = 10;
const APP_TAG = /^v\d+\.\d+\.\d+$/;

const parts = (t) => t.slice(1).split(".").map(Number);
const compare = (a, b) => parts(a).reduce((d, n, i) => d || n - parts(b)[i], 0);
const xml = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
// The notes' Markdown (release-notes.mjs): headings and lines become paragraphs, bullets a list. Stores show text only.
const plain = (s) => s.replace(/`/g, "").replace(/\[([^\]]*)\]\([^)]*\)/g, "$1").replace(/\*\*?/g, "").trim();

function description(body) {
  const blocks = [];
  let list = null;
  for (const line of (body || "").split(/\r?\n/)) {
    const item = /^\s*[-*] (.*)$/.exec(line);
    if (item) {
      if (!list) blocks.push((list = []));
      list.push(`<li>${xml(plain(item[1]))}</li>`);
      continue;
    }
    list = null;
    const text = plain(line.replace(/^#+\s*/, ""));
    if (text && !/^See the assets below/i.test(text)) blocks.push(`<p>${xml(text)}</p>`);
  }
  return blocks.map((p) => (Array.isArray(p) ? `<ul>${p.join("")}</ul>` : p)).join("");
}

/** The releases listed for `tag`: app releases only, none newer than it, newest first, `tag` heading them. */
export function listed(releases, tag) {
  let out = releases.filter((r) => APP_TAG.test(r.tag_name) && compare(r.tag_name, tag) <= 0);
  if (!out.some((r) => r.tag_name === tag)) out.unshift({ tag_name: tag, body: "", created_at: new Date().toISOString() });
  return out.sort((a, b) => compare(b.tag_name, a.tag_name)).slice(0, SHOWN);
}

/** The metainfo text for `tag`, with the hub's origin and the release list. */
export function render(text, { tag, hub, repo, releases }) {
  if (!APP_TAG.test(tag ?? "")) throw new Error("the tag must be v<major>.<minor>.<patch>");
  const origin = (hub ?? "").trim().replace(/\/+$/, "");
  if (!/^https:\/\/[^/]+$/.test(origin)) throw new Error("MDH_PUBLIC_URL must be the hub's https public origin");
  if (!/^  <releases>/m.test(text)) throw new Error("no <releases> in the metainfo file");
  const entries = listed(releases, tag).map((r) => {
    const date = (r.published_at || r.created_at).slice(0, 10);
    const desc = description(r.body);
    return [
      `    <release version="${r.tag_name.slice(1)}" date="${date}">`,
      ...(desc ? [`      <description>${desc}</description>`] : []),
      `      <url type="details">https://github.com/${repo}/releases/tag/${r.tag_name}</url>`,
      "    </release>",
    ].join("\n");
  });
  return text
    .replaceAll("@HUB_ORIGIN@", xml(origin))
    .replace(/^  <releases>[\s\S]*?^  <\/releases>/m, `  <releases>\n${entries.join("\n")}\n  </releases>`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const file = fileURLToPath(new URL("../src-tauri/linux/com.opentrader.app.metainfo.xml", import.meta.url));
  const tag = process.argv[2];
  const repo = process.env.GITHUB_REPOSITORY || "selvakumarEsra/opentrader";
  let releases = [];
  try {
    const out = execFileSync("gh", ["api", `repos/${repo}/releases?per_page=100`], { encoding: "utf8" });
    releases = JSON.parse(out);
  } catch (e) {
    console.error(`releases not read (${e.message.split("\n")[0]}): only ${tag} is listed`);
  }
  try {
    writeFileSync(file, render(readFileSync(file, "utf8"), { tag, hub: process.env.MDH_PUBLIC_URL, repo, releases }));
  } catch (e) {
    console.error(`linux-metainfo: ${e.message}`);
    process.exit(1);
  }
  console.log(`${file}: ${listed(releases, tag).length} releases, links under ${process.env.MDH_PUBLIC_URL}/opentrader/`);
}
