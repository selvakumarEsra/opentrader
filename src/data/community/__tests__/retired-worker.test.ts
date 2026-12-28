import { afterAll, beforeAll, describe, expect, it } from "vitest";
// @ts-expect-error node builtin (the project has no @types/node)
import { execFile } from "node:child_process";
// @ts-expect-error node builtin (the project has no @types/node)
import { existsSync, mkdtempSync, mkdirSync, writeFileSync, readdirSync, readFileSync } from "node:fs";
// @ts-expect-error node builtin (the project has no @types/node)
import { createServer } from "node:http";
// @ts-expect-error node builtin (the project has no @types/node)
import { tmpdir } from "node:os";
// @ts-expect-error node builtin (the project has no @types/node)
import { join } from "node:path";
// @ts-expect-error node builtin (the project has no @types/node)
import { fileURLToPath } from "node:url";

/*
 * The fork's copy of the community Worker is retired (specs/hub-community.md REQ-COMC-008): the hub serves the
 * Community; what is left is the authors' posting script against the hub's posting API, tested here against a fake
 * hub on this computer.
 */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
declare const process: any;
// A file path on every OS (`URL.pathname` reads `/D:/…` on Windows).
const ROOT = fileURLToPath(new URL("../../../../", import.meta.url));

describe("the community Worker is retired (REQ-COMC-008.A1)", () => {
  it("has no deploy/community and no community deploy workflow", () => {
    expect(existsSync(join(ROOT, "deploy/community"))).toBe(false);
    expect(existsSync(join(ROOT, ".github/workflows/community.yml"))).toBe(false);
    expect(existsSync(join(ROOT, "src-tauri/src/community.rs"))).toBe(false);
    for (const f of readdirSync(join(ROOT, ".github/workflows")) as string[]) {
      const text = readFileSync(join(ROOT, ".github/workflows", f), "utf8") as string;
      // The web image's workflow is the web build's (WEB-DOC); none deploys a community Worker.
      expect(text, f).not.toMatch(/deploy\/community|wrangler deploy.*community/);
    }
  });
});

type Hit = { method: string; url: string; auth: string };
describe("community-post.mjs against a fake hub (REQ-COMC-008.A3, A4)", () => {
  const hits: Hit[] = [];
  let failedOnce = false;
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  let server: any;
  let base = "";
  beforeAll(async () => {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    server = createServer((req: any, res: any) => {
      req.resume();
      req.on("end", () => {
        hits.push({ method: req.method, url: req.url, auth: req.headers.authorization ?? "" });
        res.setHeader("content-type", "application/json");
        if (req.method === "POST") return res.end(JSON.stringify({ post: { id: "bt1" } }));
        // The first upload meets a server that is not ready yet.
        if (req.method === "PUT" && !failedOnce) {
          failedOnce = true;
          res.statusCode = 503;
          return res.end(JSON.stringify({ error: "Unavailable." }));
        }
        res.end(JSON.stringify({ ok: true }));
      });
    });
    await new Promise<void>((r) => server.listen(0, "127.0.0.1", r));
    base = `http://127.0.0.1:${server.address().port}/community`;
  });
  afterAll(() => server.close());

  const run = (args: string[], env: Record<string, string>) =>
    new Promise<{ code: number; out: string }>((resolve) => {
      execFile(process.execPath, [join(ROOT, "scripts/community-post.mjs"), ...args], { env: { ...process.env, ...env } }, (e: { code?: number } | null, stdout: string, stderr: string) =>
        resolve({ code: e?.code ?? 0, out: stdout + stderr }),
      );
    });

  it("uploads every file after a 503, exits 0, and prints no token", async () => {
    const dir = mkdtempSync(join(tmpdir(), "bt-"));
    mkdirSync(join(dir, "s"));
    const day = 1704067200;
    const m = { avg_trade: 0.01 };
    writeFileSync(
      join(dir, "post.json"),
      JSON.stringify({
        name: "Gaps", author: "Asha", interval: "1D", first: day, split: day + 86400 * 300, last: day + 86400 * 400, periods: [],
        universe: { label: "NIFTY 50", count: 2 }, costs: {}, inputs: [], selection: {},
        summary: { default: { out: { median: m, profitable: 0.5, stocks: 2 } }, optimized: {} },
      }),
    );
    writeFileSync(join(dir, "rules.txt"), "Buy the gap.");
    writeFileSync(join(dir, "stocks.json"), "[]");
    // No `:` in the names: Windows refuses it in a file name.
    writeFileSync(join(dir, "s", "NSE_TCS.json"), "{}");
    writeFileSync(join(dir, "s", "NSE_INFY.json"), "{}");
    const token = "mdh_live_secret_token";
    const r = await run(["backtest", dir, "Gap strategy"], { COMMUNITY_URL: base, COMMUNITY_TOKEN: token, COMMUNITY_RETRY_MS: "10" });
    expect(r.code).toBe(0);
    expect(r.out).not.toContain(token);
    const puts = hits.filter((h) => h.method === "PUT" && h.auth === `Bearer ${token}`).map((h) => h.url);
    expect(new Set(puts)).toEqual(new Set(["/community/bot/backtests/bt1/stocks.json", "/community/bot/backtests/bt1/s/NSE_TCS.json", "/community/bot/backtests/bt1/s/NSE_INFY.json"]));
    expect(puts.length).toBe(4); // one tried again
    expect(hits[0]).toMatchObject({ method: "POST", url: "/community/bot/communities/c%3Abacktests/posts" });
  });

  it("refuses --as and an address that is not a community base", async () => {
    expect((await run(["post", "c:general", "t", "-", "--as", "x"], { COMMUNITY_URL: base, COMMUNITY_TOKEN: "t" })).code).toBe(2);
    expect((await run(["delete", "post", "x"], { COMMUNITY_URL: "https://hub.example", COMMUNITY_TOKEN: "t" })).code).toBe(2);
  });
});
