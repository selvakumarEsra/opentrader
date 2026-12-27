/** WEBB-DOC (specs/web-build.md): the web build's switches (REQ-WEBB-019) and the old-build reload (REQ-WEBB-018). */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { webFeature } from "../alerts-available";
import appTsx from "../../App.tsx?raw";
import headerToolbar from "../header-toolbar.ts?raw";
import railTabs from "../../window/right-rail/RightRailTabs.tsx?raw";
import rail from "../../window/right-rail/RightRail.tsx?raw";
import settings from "../../window/header/AppSettingsDialog.tsx?raw";
import menus from "../../window/chart/view/menus.tsx?raw";
import alertLayer from "../../window/chart/view/alert-layer.ts?raw";
import popups from "../../window/drawings/overlay/popups.tsx?raw";
import watchlistUi from "../../window/right-rail/watchlist/ui.ts?raw";
import shortcuts from "../../window/shell/keyboard-shortcuts.ts?raw";
import screenerTopbar from "../../window/screener/ScreenerTopbar.tsx?raw";
import communityApi from "../community/api.ts?raw";
import webImage from "../../../.github/workflows/web-image.yml?raw";
import releaseYml from "../../../.github/workflows/release.yml?raw";
import dockerfile from "../../../src-tauri/crates/server/Dockerfile?raw";
import packageJson from "../../../package.json";

describe("REQ-WEBB-019 the web build's switches", () => {
  it("A1/A2: off in the web build unless set to 1, each on its own", () => {
    expect(webFeature(undefined, true)).toBe(false);
    expect(webFeature("0", true)).toBe(false);
    expect(webFeature("true", true)).toBe(false);
    expect(webFeature("1", true)).toBe(true);
  });

  it("A3: the desktop build has every feature whatever the switches", () => {
    expect(webFeature(undefined, false)).toBe(true);
    expect(webFeature("0", false)).toBe(true);
  });

  it("A1: the alert entry points read the switch", () => {
    const files = { appTsx, headerToolbar, railTabs, rail, settings, menus, alertLayer, popups, watchlistUi, shortcuts, screenerTopbar };
    for (const [name, text] of Object.entries(files)) expect(text, name).toContain("ALERTS_AVAILABLE");
    // The community stays behind its own switch, off unless set (REQ-HSI-010).
    expect(communityApi).toMatch(/import\.meta\.env\.VITE_COMMUNITY_ENABLED === "1"/);
  });

  it("A1: the web build's switches are off in the image build", () => {
    expect(webImage).not.toMatch(/VITE_(ALERTS|SYNC|COMMUNITY)_ENABLED:\s*['"]?1/);
  });
});

describe("REQ-WEBB-018 a page opened on an old build reloads itself once", () => {
  let reload: ReturnType<typeof vi.fn>;
  let now = 5_000;
  let store: Map<string, string> | null;

  async function load(serverPage: string) {
    vi.resetModules();
    vi.stubEnv("MODE", "web");
    vi.stubGlobal("document", { querySelector: () => ({ getAttribute: () => "/assets/index-old.js" }) });
    vi.stubGlobal("fetch", vi.fn(async () => new Response(serverPage)));
    const mod = await import("../new-build");
    mod.installNewBuildCheck();
    return mod;
  }

  beforeEach(() => {
    reload = vi.fn();
    store = new Map();
    vi.stubGlobal("window", new EventTarget());
    vi.stubGlobal("location", { reload });
    vi.spyOn(performance, "now").mockImplementation(() => now);
    vi.stubGlobal("sessionStorage", {
      getItem: (k: string) => {
        if (!store) throw new Error("unavailable");
        return store.get(k) ?? null;
      },
      setItem: (k: string, v: string) => {
        if (!store) throw new Error("unavailable");
        store.set(k, v);
      },
    });
  });

  afterEach(() => {
    vi.unstubAllEnvs();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  const fail = async () => {
    window.dispatchEvent(new Event("vite:preloadError"));
    await new Promise((r) => setTimeout(r, 0));
    await new Promise((r) => setTimeout(r, 0));
  };

  it("A1: a page 5 seconds old reloads once when the server has a new build", async () => {
    now = 5_000;
    await load('<script type="module" src="/assets/index-new.js"></script>');
    await fail();
    expect(reload).toHaveBeenCalledTimes(1);
  });

  it("A2: after the reload, or 30 seconds old, the banner shows and no reload", async () => {
    now = 5_000;
    store!.set("ot:new-build-reloaded", "/assets/index-old.js");
    let mod = await load('<script type="module" src="/assets/index-new.js"></script>');
    await fail();
    expect(reload).not.toHaveBeenCalled();
    expect(mod.newBuild()).toBe(true);
    store!.clear();
    now = 30_000;
    mod = await load('<script type="module" src="/assets/index-new.js"></script>');
    await fail();
    expect(reload).not.toHaveBeenCalled();
    expect(mod.newBuild()).toBe(true);
  });

  it("A3: without the tab's session storage, no reload", async () => {
    now = 5_000;
    store = null;
    await load('<script type="module" src="/assets/index-new.js"></script>');
    await fail();
    expect(reload).not.toHaveBeenCalled();
  });

  it("the same build on the server: no reload", async () => {
    await load('<script type="module" src="/assets/index-old.js"></script>');
    await fail();
    expect(reload).not.toHaveBeenCalled();
  });
});


describe("REQ-WEBB-015 the image runs unprivileged with two allocator pools", () => {
  it("A1: MALLOC_ARENA_MAX=2, a user other than root, a writable cache volume", () => {
    const d = dockerfile;
    expect(d).toMatch(/MALLOC_ARENA_MAX=2/);
    expect(d).toMatch(/^USER nobody$/m);
    expect(d).toMatch(/chown -R nobody:nogroup \/data/);
    expect(d).toMatch(/OPENTRADER_CACHE_DIR=\/data\/cache/);
  });
});

describe("REQ-WEBB-017 each fork release publishes the web image under its exact version", () => {
  const release = releaseYml;
  const image = webImage;

  it("A1: the fork's release builds and pushes ghcr.io/selvakumaresra/opentrader-web:<version> for linux/arm64", () => {
    expect(release).toMatch(/web-image:\n(.*\n)*?\s+if: .*github\.repository == 'selvakumarEsra\/opentrader'/);
    expect(release).toMatch(/uses: \.\/\.github\/workflows\/web-image\.yml\n\s+with:\n.*\n\s+push: true/);
    expect(image).toContain('image="ghcr.io/${GITHUB_REPOSITORY,,}-web"');
    expect(image).toContain("tauri.conf.json').version");
    expect(image).toMatch(/platforms: linux\/arm64/);
    expect(image).not.toMatch(/:latest/);
  });

  it("A2: a version already published fails the image step", () => {
    expect(image).toMatch(/docker manifest inspect "\$TAGS"[\s\S]*exit 1/);
  });

  it("A3: a failed image leaves the release a draft", () => {
    expect(release).toMatch(/publish:\n\s+needs: \[[^\]]*\bweb-image\b[^\]]*\]/);
    expect(release).toContain("(needs['web-image'].result == 'success' || needs['web-image'].result == 'skipped')");
  });
});

describe("REQ-WEBB-017 the web build has the heap it needs wherever it runs", () => {
  it("A4: build:web sets Node's heap itself, with no shell syntax, and the image workflow runs it", () => {
    const script = (packageJson as { scripts: Record<string, string> }).scripts["build:web"];
    expect(script).toMatch(/^node --max-old-space-size=\d{4,} node_modules\/vite\/bin\/vite\.js build --mode web$/);
    expect(Number(/--max-old-space-size=(\d+)/.exec(script)![1])).toBeGreaterThanOrEqual(6144);
    expect(webImage).toMatch(/run: npm run build:web/);
  });
});
