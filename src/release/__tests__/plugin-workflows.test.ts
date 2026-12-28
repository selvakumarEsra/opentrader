import { describe, expect, it } from "vitest";
import ibkr from "../../../.github/workflows/plugin-ibkr.yml?raw";
import mt5 from "../../../.github/workflows/plugin-mt5.yml?raw";
import release from "../../../.github/workflows/release.yml?raw";

// REQ-UPS-011 / REQ-UPS-010.A4: the IBKR and MT5 plugin workflows build on Windows, sign with the fork's release key
// and release only in selvakumarEsra/opentrader; the app's release checks its plugin catalog before publishing it.
// (actionlint checks the YAML itself; this checks what the requirements ask of it.)

/** The workflow without its comment lines. */
const code = (yml: string) =>
  yml
    .split("\n")
    .filter((l) => !l.trim().startsWith("#"))
    .join("\n");

/** The text of one top-level job (from `  <name>:` to the next job). */
function job(yml: string, name: string): string {
  const lines = code(yml).split("\n");
  const start = lines.findIndex((l) => l === `  ${name}:`);
  if (start < 0) return "";
  const end = lines.findIndex((l, i) => i > start && /^ {2}[a-z][\w-]*:\s*$/.test(l));
  return lines.slice(start, end < 0 ? undefined : end).join("\n");
}

describe.each([
  ["ibkr", ibkr],
  ["mt5", mt5],
])("the %s plugin workflow", (id, yml) => {
  const build = job(yml, "build");
  const rel = job(yml, "release");

  it(`runs on a tag plugin-${id}-v<version>, when the app's release calls it, and by hand`, () => {
    expect(code(yml)).toContain(`tags: ['plugin-${id}-v*']`);
    expect(code(yml)).toMatch(/workflow_call:\n\s+inputs:\n\s+release_tag:/);
    expect(code(yml)).toContain("workflow_dispatch:");
  });

  it("builds the Windows package on a Windows runner", () => {
    expect(build).toContain("runs-on: windows-latest");
    expect(code(yml)).not.toMatch(/macos|ubuntu-22/);
  });

  it("signs with the fork's release key from the secrets, and fails without it before packaging", () => {
    expect(build).toContain("TAURI_SIGNING_PRIVATE_KEY: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}");
    expect(build).toContain("TAURI_SIGNING_PRIVATE_KEY_PASSWORD: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY_PASSWORD }}");
    const check = build.indexOf("- name: Check signing secrets");
    expect(check).toBeGreaterThan(0);
    expect(build.slice(check, build.indexOf("- name:", check + 1))).toMatch(/if \[ -z "\$TAURI_SIGNING_PRIVATE_KEY" \]; then[\s\S]*exit 1/);
    expect(check).toBeLessThan(build.indexOf("- name: Package"));
    // No unsigned path: the Sign step always runs, and there is no "Not signed" step.
    const sign = build.slice(build.indexOf("- name: Sign"), build.indexOf("- name: Attest"));
    expect(sign).not.toMatch(/^\s+if:/m);
    expect(sign).toContain('signer sign "$ZIP"');
    expect(sign).toContain('test -f "$ZIP.sig"');
    expect(sign).toContain(`python ../package.py entry ${id} "$ZIP" windows > dist/catalog-entry-${id}-windows.json`);
    expect(build).not.toContain("Not signed");
  });

  it("releases only in selvakumarEsra/opentrader", () => {
    expect(code(yml)).toContain("RELEASE_REPO: selvakumarEsra/opentrader");
    expect(rel).toMatch(/if: github\.repository == 'selvakumarEsra\/opentrader' && /);
    expect(rel).toContain(`pattern: ${id}-*`);
    expect(rel).toContain(`sha256sum * > ${id}-SHA256SUMS`);
    expect(rel).toContain('gh release upload "$TAG" -R "$RELEASE_REPO"');
    expect(code(yml)).not.toContain("deepentropy");
  });
});

describe("the app's release workflow", () => {
  it("adds the IBKR and MT5 packages to the release, in the fork only, and waits for them", () => {
    for (const id of ["ibkr", "mt5"]) {
      const j = job(release, `plugins-${id}`);
      expect(j).toContain(`uses: ./.github/workflows/plugin-${id}.yml`);
      expect(j).toContain("github.repository == 'selvakumarEsra/opentrader'");
      expect(j).toContain("secrets: inherit");
    }
    expect(job(release, "publish")).toContain("needs: [draft, build, plugins, plugins-india, plugins-ibkr, plugins-mt5, web-image, community-site]");
  });

  it("checks the plugin catalog before uploading it", () => {
    const publish = job(release, "publish");
    const check = publish.indexOf("node scripts/check-plugin-catalog.mjs catalog.json packages");
    const upload = publish.indexOf('gh release upload "$TAG" -R "$GITHUB_REPOSITORY" --clobber catalog.json');
    expect(check).toBeGreaterThan(0);
    expect(upload).toBeGreaterThan(check);
    expect(publish).toContain("src-tauri/tauri.conf.json");
  });
});

// REQ-COMC-019: each fork release carries the Community website as community-site.tar.gz, which the hub's image pins.
describe("the Community website archive in the release", () => {
  const j = job(release, "community-site");

  it("is built in the fork only, from the release's tag, with the community build", () => {
    expect(j).toContain("needs: draft");
    expect(j).toContain("if: needs.draft.outputs.release_id != '' && github.repository == 'selvakumarEsra/opentrader'");
    expect(j).toContain("ref: ${{ inputs.tag || github.ref_name }}");
    expect(j).toContain("run: npm run build:community");
    expect(j).not.toMatch(/VITE_[A-Z_]+:/); // no hub address and no upstream server built in
  });

  it("packages dist-community at the archive's root with its sha256, and uploads both to the draft release", () => {
    const pack = j.indexOf("- name: Package community-site.tar.gz");
    const upload = j.indexOf("- name: Upload to the draft release");
    expect(pack).toBeGreaterThan(j.indexOf("run: npm run build:community"));
    expect(upload).toBeGreaterThan(pack);
    expect(j).toContain("test -f dist-community/index.html");
    expect(j).toMatch(/tar [^\n]*--owner=0 --group=0[^\n]*-C dist-community -czf community-site\.tar\.gz \./);
    expect(j).toContain("sha256sum community-site.tar.gz");
    expect(j).toContain('gh release upload "$TAG" -R "$GITHUB_REPOSITORY" --clobber community-site.tar.gz community-site.tar.gz.sha256');
  });

  it("holds the release back when it fails", () => {
    const publish = job(release, "publish");
    expect(publish).toContain("community-site]");
    expect(publish).toContain("(needs['community-site'].result == 'success' || needs['community-site'].result == 'skipped')");
  });
});
