import { describe, expect, it } from "vitest";
import catalog from "../../../plugins/catalog.json";
import tauriConf from "../../../src-tauri/tauri.conf.json";
import { RELEASES, catalogProblems, minisignProblem, releaseKey } from "../../../scripts/check-plugin-catalog.mjs";

// A package signed by `tauri signer sign` with a throwaway key (not the release key), and that key's public half.
const PACKAGE = new TextEncoder().encode("fixture plugin package\n");
const TEST_KEY =
  "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEQ3NUI0Q0UzQzNCNzBEOUMKUldTY0RiZkQ0MHhiMTNTbnQwZGYzZUg4ZTd0b2N0L3kvb0FnL3BEQ0txTndYSFl3cXplcHZNTHMK";
const TEST_SIG =
  "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVTY0RiZkQ0MHhiMTk0Nk4rTVJlMFlTM2UxVTJoOUtBdWhRTyt2QzZBVnNydnUvNDh6eGxnVk9pMmU3L2UySlpYY1FSRUgyNVY4cWVHNVFDT0krelNzcE1tblQrbnMwYVFrPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4Mjg3OTg4CWZpbGU6ZGVtby0xLjAuMC56aXAKOTcyL2VuL2lvWmh4akdZc2g2T2g1VFVmT29aRjgzZHRBMVhlUzFnMkVzTm9TYTRVV3ZDU3BrY0FqZXJiTTJSbnJXbHVvUHF1cWQrLzFNMTFnSUtoRFE9PQo=";

// Upstream's ibkr 0.5.0 entry, as the catalog had it before the fork dropped it: signed with upstream's key.
const UPSTREAM_IBKR = {
  id: "ibkr",
  version: "0.5.0",
  platforms: ["windows"],
  url: "https://github.com/deepentropy/opentrader/releases/download/plugin-ibkr-v0.5.0/ibkr-0.5.0.zip",
  sha256: "723c706a68401b9258b3736c9e8a546fa9ae7ce421aa00906f9d478a2d18b43a",
  signature:
    "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVRdGx6RUJ3cGVSM3ArZjdSYzNWMm00eGs3MlBMaFNrK0tSZGVzemZaaHEvdUVaM0dwK0RoeXpWcW0vL3ZLRkR5bmcweUxuS0hXR255VkI0MDlRMTJjSE1YaGNJWHVpb2c4PQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk1NDMxMDEwCWZpbGU6aWJrci0wLjUuMC56aXAKd1NGcmJKUDVWMXBGYWpFR0E4RnVFMlBpTW1uTGowV1JTa1hpcmxTSVU4TEJVVGF3U1hYMGZFVURXWE0zUkZra00xdHN3QXJheExYeE1yZlR2d1ZyREE9PQo=",
};

async function sha256(bytes: Uint8Array): Promise<string> {
  const d = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  return Array.from(d, (b) => b.toString(16).padStart(2, "0")).join("");
}

describe("the fork's plugin catalog (REQ-UPS-010)", () => {
  it("every catalog url is a download of a selvakumarEsra/opentrader release", () => {
    expect(RELEASES).toBe("https://github.com/selvakumarEsra/opentrader/releases/download/");
    for (const e of catalog.plugins as { url: string }[]) expect(e.url.startsWith(RELEASES), e.url).toBe(true);
    expect(catalogProblems(catalog, releaseKey(tauriConf))).toEqual([]);
  });

  it("names an entry released upstream", () => {
    expect(catalogProblems({ plugins: [UPSTREAM_IBKR] }, releaseKey(tauriConf))).toEqual([
      `ibkr 0.5.0 windows: ${UPSTREAM_IBKR.url} is not a release of selvakumarEsra/opentrader`,
    ]);
  });

  it("checks a package's checksum and its signature against the release key", async () => {
    const sha = await sha256(PACKAGE);
    const entry = { id: "demo", version: "1.0.0", platforms: ["windows"], url: `${RELEASES}plugin-demo-v1.0.0/demo-1.0.0.zip`, sha256: sha, signature: TEST_SIG };
    expect(catalogProblems({ plugins: [entry] }, TEST_KEY, () => PACKAGE)).toEqual([]);

    const changed = new TextEncoder().encode("fixture plugin package!\n");
    const problems = catalogProblems({ plugins: [entry] }, TEST_KEY, () => changed);
    expect(problems).toHaveLength(2);
    expect(problems[0]).toMatch(/sha256/);
    expect(problems[1]).toMatch(/does not match the package/);
  });

  it("refuses a package signed with upstream's key: the fork's release key is another", () => {
    const key = releaseKey(tauriConf);
    expect(minisignProblem(PACKAGE, TEST_SIG, TEST_KEY)).toBeNull();
    expect(minisignProblem(PACKAGE, UPSTREAM_IBKR.signature, key)).toBe("the signature is from another key than the app's release key");
    expect(minisignProblem(PACKAGE, TEST_SIG, key)).toBe("the signature is from another key than the app's release key");
    const moved = { ...UPSTREAM_IBKR, url: `${RELEASES}plugin-ibkr-v0.5.0/ibkr-0.5.0.zip` };
    expect(catalogProblems({ plugins: [moved] }, key, () => PACKAGE).some((p) => p.includes("another key"))).toBe(true);
  });
});
