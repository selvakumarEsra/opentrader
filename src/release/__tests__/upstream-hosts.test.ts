import { describe, expect, it } from "vitest";
import releaseWorkflow from "../../../.github/workflows/release.yml?raw";

// REQ-UPS-015: a release build calls no upstream `*.opentrader.markets` host but the market-data gateway
// (api.opentrader.markets). Every other such host named in the app's sources, its plugins, tauri.conf.json or the
// release workflow is listed below with why it is never called by a release build; a new one fails this test.
const SOURCES = {
  ...import.meta.glob(["/src/**/*.{ts,tsx}", "!**/__tests__/**"], { query: "?raw", import: "default", eager: true }),
  ...import.meta.glob(["/src-tauri/src/**/*.rs", "/src-tauri/crates/**/*.rs", "!**/target/**"], { query: "?raw", import: "default", eager: true }),
  ...import.meta.glob(["/plugins/**/*.{rs,py,ps1,mq5,mqh,json,toml}", "!**/target/**", "!**/dist/**"], { query: "?raw", import: "default", eager: true }),
  ...import.meta.glob("/src-tauri/tauri.conf.json", { query: "?raw", import: "default", eager: true }),
} as Record<string, string>;

const GATEWAY = "api";

/** Files (or folders, ending in /) that name another upstream host, the host, and why a release build never calls it. */
const GATED: { path: string; host: string; reason: string }[] = [
  { path: "/src/data/community/api.ts", host: "community", reason: "upstream's community server: request() refuses while COMMUNITY_ENABLED is false (unset in releases)" },
  { path: "/src/community-shared/parts.tsx", host: "community", reason: "the contact link of the community views, shown only with COMMUNITY_ENABLED" },
  { path: "/src/window/right-rail/community/CommunityPanel.tsx", host: "community", reason: "a website link of the Community tab, absent while COMMUNITY_ENABLED is false" },
  { path: "/src/community-site/", host: "community", reason: "upstream's Community website (vite --mode community), not part of the app's build" },
  { path: "/src/data/chart-link.ts", host: "demo", reason: "the address a copied chart link names, never requested by the app" },
];

const HOST = /\b([a-z0-9-]+)\.opentrader\.markets\b/gi;

function hostsIn(text: string): Set<string> {
  return new Set([...text.matchAll(HOST)].map((m) => m[1].toLowerCase()));
}

describe("upstream hosts in a release build (REQ-UPS-015)", () => {
  it("scans the app, its crates, the plugins and tauri.conf.json", () => {
    const files = Object.keys(SOURCES);
    expect(files.some((f) => f.startsWith("/src/data/"))).toBe(true);
    expect(files.some((f) => f.startsWith("/src-tauri/crates/core/src/data/"))).toBe(true);
    expect(files.some((f) => f.startsWith("/plugins/ibkr/"))).toBe(true);
    expect(files).toContain("/src-tauri/tauri.conf.json");
  });

  it("names no *.opentrader.markets host but api.opentrader.markets outside the gated spots", () => {
    const found: string[] = [];
    const used = new Set<(typeof GATED)[number]>();
    for (const [path, text] of Object.entries(SOURCES)) {
      for (const host of hostsIn(text)) {
        if (host === GATEWAY) continue;
        const gate = GATED.find((g) => g.host === host && (g.path.endsWith("/") ? path.startsWith(g.path) : path === g.path));
        if (gate) used.add(gate);
        else found.push(`${path}: ${host}.opentrader.markets`);
      }
    }
    expect(found).toEqual([]);
    // A gated spot that no longer names its host is taken off the list.
    expect(GATED.filter((g) => !used.has(g)).map((g) => g.path)).toEqual([]);
  });

  it("the usage events go to no upstream host", () => {
    expect(hostsIn(SOURCES["/src/data/analytics.ts"])).toEqual(new Set());
  });

  it("the release workflow's builds set no upstream host and leave community off", () => {
    const code = releaseWorkflow
      .split("\n")
      .filter((l) => !l.trim().startsWith("#"))
      .join("\n");
    expect([...hostsIn(code)].filter((h) => h !== GATEWAY)).toEqual([]);
    const community = /VITE_COMMUNITY_ENABLED:\s*['"]?([^'"\s]*)/.exec(code);
    expect(community === null || community[1] === "0").toBe(true);
    expect(code).not.toMatch(/VITE_PAID_ENABLED:\s*['"]?1/);
    expect(code).not.toMatch(/VITE_ANALYTICS_URL:[^\n]*opentrader\.markets/);
  });
});
