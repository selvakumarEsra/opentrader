/**
 * Checks of the upstream merge itself (specs/upstream-sync.md): the script and drawing library versions no merge step
 * lowers (REQ-UPS-016), and the server clock taken only with the commits that keep it out of the study and script run
 * keys (REQ-UPS-005.A4). The history checks need a whole git checkout; a shallow clone or an export skips them.
 */
import { describe, expect, it } from "vitest";
// @ts-expect-error node builtin (the project has no @types/node)
import { execFileSync } from "node:child_process";
import pkg from "../../package.json";
import lock from "../../package-lock.json";

/** The versions the fork stays on (REQ-UPS-016). */
const FLOORS = { oakscriptjs: "0.29.0", "lightweight-charts-indicators": "0.30.0", drawingRef: "0.12.2" } as const;

/** `a` compared with `b`, as versions `x.y.z` (a leading `^`, `~`, `>=` or `v` ignored): negative when lower. */
function compareVersions(a: string, b: string): number {
  const parts = (v: string) => v.replace(/^[\^~>=v\s]+/, "").split(/[.-]/).slice(0, 3).map((x) => Number.parseInt(x, 10) || 0);
  const [x, y] = [parts(a), parts(b)];
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] - y[i];
  return 0;
}

interface Manifest {
  dependencies?: Record<string, string>;
  devDependencies?: Record<string, string>;
  config?: { drawingRef?: string };
}

/** What a `package.json` asks below the floors: one line per library, empty when none. */
function lowered(manifest: Manifest): string[] {
  const deps = { ...manifest.devDependencies, ...manifest.dependencies };
  const out: string[] = [];
  for (const name of ["oakscriptjs", "lightweight-charts-indicators"] as const) {
    const asked = deps[name];
    if (!asked || compareVersions(asked, FLOORS[name]) < 0) out.push(`${name} ${asked ?? "missing"}`);
  }
  const ref = manifest.config?.drawingRef;
  if (!ref || compareVersions(ref, FLOORS.drawingRef) < 0) out.push(`drawingRef ${ref ?? "missing"}`);
  return out;
}

/** What `after` asks lower than `before` did: one line per library, empty when none. */
function loweredFrom(before: Manifest, after: Manifest): string[] {
  const ask = (m: Manifest): Record<string, string | undefined> => ({ ...m.devDependencies, ...m.dependencies, drawingRef: m.config?.drawingRef });
  const [a, b] = [ask(before), ask(after)];
  return (["oakscriptjs", "lightweight-charts-indicators", "drawingRef"] as const)
    .filter((name) => a[name] && (!b[name] || compareVersions(b[name]!, a[name]!) < 0))
    .map((name) => `${name} ${a[name]} → ${b[name] ?? "missing"}`);
}

function git(args: string[]): string | null {
  try {
    return String(execFileSync("git", args, { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] })).trim();
  } catch {
    return null;
  }
}

/** The fork's sync point with upstream (merge-review/MERGE-REVIEW.md): the merge's steps are the commits after it. */
const SYNC_POINT = "4f10f743";
const wholeHistory = git(["rev-parse", "--is-shallow-repository"]) === "false" && git(["cat-file", "-t", SYNC_POINT]) === "commit";

describe("REQ-UPS-016 the fork's library versions", () => {
  it("REQ-UPS-016.A1 package.json asks the floors or later and the lock file resolves to them", () => {
    expect(lowered(pkg as Manifest)).toEqual([]);
    const packages = (lock as { packages: Record<string, { version?: string }> }).packages;
    for (const name of ["oakscriptjs", "lightweight-charts-indicators"] as const) {
      const resolved = packages[`node_modules/${name}`]?.version ?? "0";
      expect(compareVersions(resolved, FLOORS[name]), `${name} resolves to ${resolved}`).toBeGreaterThanOrEqual(0);
    }
    // The script library the indicators use is the app's own, not an older copy of theirs.
    expect(packages["node_modules/lightweight-charts-indicators/node_modules/oakscriptjs"]).toBeUndefined();
  });

  it("REQ-UPS-016.A3 a package.json that lowers a version is refused", () => {
    expect(lowered({ dependencies: { oakscriptjs: "^0.28.4", "lightweight-charts-indicators": "^0.30.0" }, config: { drawingRef: "v0.12.2" } })).toEqual([
      "oakscriptjs ^0.28.4",
    ]);
    expect(lowered({ dependencies: { oakscriptjs: "^0.29.1", "lightweight-charts-indicators": "^0.29.9" }, config: { drawingRef: "v0.11.2" } })).toEqual([
      "lightweight-charts-indicators ^0.29.9",
      "drawingRef v0.11.2",
    ]);
    expect(lowered({ dependencies: { oakscriptjs: "^0.30.0", "lightweight-charts-indicators": "^1.0.0" }, config: { drawingRef: "v0.12.10" } })).toEqual([]);
  });

  it("REQ-UPS-016.A3 a step that lowers a version from the one before it is refused", () => {
    const before = { dependencies: { oakscriptjs: "^0.29.0", "lightweight-charts-indicators": "^0.30.0" }, config: { drawingRef: "v0.12.2" } };
    expect(loweredFrom(before, { ...before, dependencies: { ...before.dependencies, oakscriptjs: "^0.28.0" } })).toEqual(["oakscriptjs ^0.29.0 → ^0.28.0"]);
    expect(loweredFrom(before, { ...before, config: { drawingRef: "v0.13.0" } })).toEqual([]);
  });

  it.skipIf(!wholeHistory)("REQ-UPS-016.A3 no step since the sync with upstream lowered a version in package.json", () => {
    const steps = (git(["log", "--format=%H", `${SYNC_POINT}..HEAD`, "--", "package.json"]) ?? "").split("\n").filter(Boolean);
    expect(steps.length).toBeGreaterThan(0);
    for (const step of steps) {
      const [after, before] = [git(["show", `${step}:package.json`]), git(["show", `${step}^:package.json`])];
      if (after && before) expect(loweredFrom(JSON.parse(before) as Manifest, JSON.parse(after) as Manifest), `package.json at ${step.slice(0, 8)}`).toEqual([]);
    }
  });
});

/** The upstream commits of the server clock (#422) and of the run keys that leave it out (#249), with their rows in
 *  merge-review/cherry-pick-plan.tsv; the merge's waves by those rows (MERGE-REVIEW.md, How to apply). */
const CLOCK = "7333ed79";
const KEY_COMMITS = ["b68baad2", "f293cb50", "91c23d45"];
const PLAN_ROWS: Record<string, number> = { "7333ed79": 67, b68baad2: 91, f293cb50: 104, "91c23d45": 105 };
const WAVES = [
  [1, 66],
  [67, 110],
  [111, 165],
  [166, 225],
  [226, 328],
] as const;

function waveOf(row: number): number {
  return WAVES.findIndex(([a, b]) => row >= a && row <= b) + 1;
}

describe("REQ-UPS-005 the server clock comes with the run keys that leave it out", () => {
  it("REQ-UPS-005.A4 the four commits are of one wave", () => {
    const waves = new Set([CLOCK, ...KEY_COMMITS].map((h) => waveOf(PLAN_ROWS[h])));
    expect([...waves]).toEqual([2]);
  });

  it.skipIf(!wholeHistory)("REQ-UPS-005.A4 the branch that takes the clock takes the three key commits", () => {
    const picked = (hash: string) => (git(["log", "--format=%H", "-F", `--grep=cherry picked from commit ${hash}`, "HEAD"]) ?? "").split("\n").filter(Boolean);
    const clock = picked(CLOCK);
    if (clock.length === 0) return; // the clock not taken: nothing to keep it company
    for (const h of KEY_COMMITS) expect(picked(h), `the pick of ${h}`).toHaveLength(1);
  });
});
