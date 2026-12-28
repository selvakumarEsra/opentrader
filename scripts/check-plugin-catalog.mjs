// The plugin catalog check (REQ-UPS-010): every entry of a catalog is a package released in OUR repository,
// selvakumarEsra/opentrader, whose bytes match the entry's sha256 and whose signature checks against the app's release
// key (plugins.updater.pubkey of src-tauri/tauri.conf.json), as the app checks it at install. The Release workflow
// runs it on the catalog it merged, with the packages of the draft release, before it uploads the catalog.
//
//   node scripts/check-plugin-catalog.mjs CATALOG [PACKAGES_DIR]
//
// Without PACKAGES_DIR only the addresses are checked (plugins/catalog.json of the repository). With it, each entry's
// package is read from PACKAGES_DIR/<file name of its url>. Exits 1, naming every problem, when one entry fails.
import { createHash, createPublicKey, verify } from "node:crypto";
import { readFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

/** Where the fork's plugin packages are released. */
export const RELEASES = "https://github.com/selvakumarEsra/opentrader/releases/download/";

const ED25519_SPKI = Uint8Array.from([0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00]);

const b64 = (s) => Buffer.from(String(s).trim(), "base64");
/** The base64 lines of a minisign file (its comment lines left out). */
const lines = (text) => text.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);

/**
 * Check `bytes` against a minisign `signature` with `pubkey`, both base64 as tauri.conf.json and `tauri signer sign`
 * write them. Returns null when it checks, else why not.
 */
export function minisignProblem(bytes, signature, pubkey) {
  try {
    const keyLine = lines(b64(pubkey).toString("utf8")).find((l) => !l.startsWith("untrusted comment:"));
    const key = b64(keyLine);
    if (key.length !== 42 || key.subarray(0, 2).toString("latin1") !== "Ed") return "the release key is not a minisign public key";
    const sigLines = lines(b64(signature).toString("utf8"));
    const sigLine = sigLines.find((l) => !l.includes("comment:"));
    const trusted = sigLines.find((l) => l.startsWith("trusted comment: "));
    const global = sigLines[sigLines.indexOf(trusted) + 1];
    if (!sigLine || !trusted || !global) return "the signature is not a minisign signature";
    const sig = b64(sigLine);
    if (sig.length !== 74) return "the signature is not a minisign signature";
    const alg = sig.subarray(0, 2).toString("latin1");
    if (!sig.subarray(2, 10).equals(key.subarray(2, 10))) return "the signature is from another key than the app's release key";
    const pk = createPublicKey({ key: Buffer.concat([ED25519_SPKI, key.subarray(10)]), format: "der", type: "spki" });
    const message = alg === "ED" ? createHash("blake2b512").update(bytes).digest() : alg === "Ed" ? Buffer.from(bytes) : null;
    if (!message) return `unknown signature algorithm ${alg}`;
    if (!verify(null, message, pk, sig.subarray(10))) return "the signature does not match the package";
    const comment = Buffer.from(trusted.slice("trusted comment: ".length), "utf8");
    if (!verify(null, Buffer.concat([sig.subarray(10), comment]), pk, b64(global))) return "the signature's trusted comment does not check";
    return null;
  } catch (e) {
    return `the signature does not read (${e instanceof Error ? e.message : e})`;
  }
}

/** The problems of a catalog: `packageOf(entry)` gives an entry's package bytes, or null to check addresses only. */
export function catalogProblems(catalog, pubkey, packageOf = () => null) {
  const problems = [];
  const entries = catalog?.plugins;
  if (!Array.isArray(entries)) return ["the catalog has no plugins list"];
  for (const e of entries) {
    const name = `${e?.id ?? "?"} ${e?.version ?? "?"} ${e?.platforms?.[0] ?? ""}`.trim();
    if (typeof e?.url !== "string" || !e.url.startsWith(RELEASES)) {
      problems.push(`${name}: ${e?.url} is not a release of selvakumarEsra/opentrader`);
      continue;
    }
    const bytes = packageOf(e);
    if (bytes == null) continue;
    const sha = createHash("sha256").update(bytes).digest("hex");
    if (sha !== String(e.sha256).toLowerCase()) problems.push(`${name}: the package's sha256 is ${sha}, the catalog says ${e.sha256}`);
    const why = minisignProblem(bytes, e.signature ?? "", pubkey);
    if (why) problems.push(`${name}: ${why}`);
  }
  return problems;
}

/** plugins.updater.pubkey of a tauri.conf.json. */
export function releaseKey(tauriConf) {
  return tauriConf?.plugins?.updater?.pubkey;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const [catalogPath, packagesDir] = process.argv.slice(2);
  if (!catalogPath) {
    console.error("usage: node scripts/check-plugin-catalog.mjs CATALOG [PACKAGES_DIR]");
    process.exit(2);
  }
  const root = join(dirname(fileURLToPath(import.meta.url)), "..");
  const pubkey = releaseKey(JSON.parse(readFileSync(join(root, "src-tauri", "tauri.conf.json"), "utf8")));
  const catalog = JSON.parse(readFileSync(catalogPath, "utf8"));
  const problems = catalogProblems(catalog, pubkey, packagesDir
    ? (e) => {
        const file = join(packagesDir, basename(new URL(e.url).pathname));
        try {
          return readFileSync(file);
        } catch {
          return new Uint8Array(0); // a missing package: its checksum and signature fail
        }
      }
    : undefined);
  for (const p of problems) console.error(`::error::Plugin catalog: ${p}`);
  if (problems.length) process.exit(1);
  console.log(`Plugin catalog: ${catalog.plugins.length} entr${catalog.plugins.length === 1 ? "y" : "ies"} checked${packagesDir ? " (addresses, checksums, signatures)" : " (addresses)"}.`);
}
