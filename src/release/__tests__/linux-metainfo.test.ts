import { describe, expect, it } from "vitest";
// @ts-expect-error plain JavaScript script (scripts/)
import { render, SHOWN } from "../../../scripts/linux-metainfo.mjs";
import tauriConf from "../../../src-tauri/tauri.conf.json";

// market-data-hub specs/public-site.md REQ-SITE-013: the .deb and .rpm carry an AppStream file pointing at the hub's
// site. `appstreamcli validate` is not run here (not on the build machines); the test checks the parts the
// requirement fixes and that the file is well-formed XML with AppStream's required elements.

const files = import.meta.glob("../../../src-tauri/linux/*.xml", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
const TEMPLATE = Object.values(files)[0];
const HUB = "https://hub.example.in";
const rel = (tag: string, created = "2026-12-01T00:00:00Z", body = "") => ({ tag_name: tag, created_at: created, published_at: created, body });
const RELEASES = [
  rel("v0.4.43", "2026-12-24T00:00:00Z"),
  rel("v0.4.42", "2026-12-20T00:00:00Z", "## Fixes\n- A **bold** fix with `code` & [a link](https://x)\nSee the assets below."),
  rel("plugin-zerodha-v0.2.0", "2026-12-21T00:00:00Z"),
  ...Array.from({ length: 12 }, (_, i) => rel(`v0.4.${41 - i}`, `2026-11-${String(28 - i).padStart(2, "0")}T00:00:00Z`)),
];

/** Well-formed XML (balanced tags, escaped text), as a small tree: name, attributes, text, children. */
type El = { name: string; attrs: Record<string, string>; text: string; kids: El[] };
function doc(src: string): El {
  const body = src.replace(/<\?xml[^>]*\?>/, "").replace(/<!--[\s\S]*?-->/g, "");
  const root: El = { name: "#doc", attrs: {}, text: "", kids: [] };
  const stack = [root];
  const re = /<(\/?)([A-Za-z_][\w.-]*)((?:\s+[\w:-]+="[^"<]*")*)\s*(\/?)>|([^<]+)/gy;
  let m: RegExpExecArray | null;
  let at = 0;
  while ((m = re.exec(body))) {
    at = re.lastIndex;
    const top = stack[stack.length - 1];
    if (m[5] !== undefined) {
      expect(m[5]).not.toMatch(/&(?!amp;|lt;|gt;|quot;|apos;)/);
      top.text += m[5];
    } else if (m[1]) {
      expect(stack.pop()?.name).toBe(m[2]);
    } else {
      const attrs = Object.fromEntries([...m[3].matchAll(/([\w:-]+)="([^"]*)"/g)].map((x) => [x[1], x[2]]));
      const el: El = { name: m[2], attrs, text: "", kids: [] };
      top.kids.push(el);
      if (!m[4]) stack.push(el);
    }
  }
  expect(at).toBe(body.length);
  expect(stack).toHaveLength(1);
  expect(root.kids).toHaveLength(1);
  return root.kids[0];
}
const all = (e: El, name: string): El[] => [...(e.name === name ? [e] : []), ...e.kids.flatMap((k) => all(k, name))];
const one = (e: El, name: string, attr?: [string, string]) => all(e, name).find((x) => !attr || x.attrs[attr[0]] === attr[1]);

describe("the Linux packages' AppStream file", () => {
  const out: string = render(TEMPLATE, { tag: "v0.4.42", hub: HUB + "/", repo: "selvakumarEsra/opentrader", releases: RELEASES });
  const d = doc(out);
  const text = (name: string, attr?: [string, string]) => one(d, name, attr)?.text.trim();

  it("A1 is well-formed AppStream with the fork's app id, and its first release is the tag's version", () => {
    expect(d.name).toBe("component");
    expect(d.attrs.type).toBe("desktop-application");
    expect(text("id")).toBe(tauriConf.identifier);
    for (const n of ["name", "summary", "description", "metadata_license", "project_license", "launchable", "content_rating"]) expect(one(d, n)).toBeDefined();
    expect(all(d, "release")[0].attrs.version).toBe("0.4.42");
    expect(out).toContain("<li>A bold fix with code &amp; a link</li>");
    expect(out).not.toContain("See the assets below");
  });

  it("is installed by the .deb and the .rpm", () => {
    for (const kind of ["deb", "rpm"] as const) {
      expect(tauriConf.bundle.linux[kind].files["/usr/share/metainfo/com.opentrader.app.metainfo.xml"]).toBe("linux/com.opentrader.app.metainfo.xml");
    }
  });

  it("A2 homepage, help and screenshot are under the hub's /opentrader/; nothing points at upstream", () => {
    expect(text("url", ["type", "homepage"])).toBe(`${HUB}/opentrader/`);
    expect(text("url", ["type", "help"])).toBe(`${HUB}/opentrader/guide/`);
    expect(text("image")?.startsWith(`${HUB}/opentrader/`)).toBe(true);
    expect(text("url", ["type", "bugtracker"])).toBe("https://github.com/selvakumarEsra/opentrader/issues");
    expect(out).not.toMatch(/opentrader\.markets|deepentropy|@HUB_ORIGIN@/);
    expect(() => render(TEMPLATE, { tag: "v0.4.42", hub: "", repo: "r", releases: [] })).toThrow(/MDH_PUBLIC_URL/);
    expect(() => render(TEMPLATE, { tag: "v0.4.42", hub: "http://hub.example", repo: "r", releases: [] })).toThrow(/https/);
  });

  it("A3 no plugin release, none newer than the tag, at most 10", () => {
    const versions = all(d, "release").map((r) => r.attrs.version);
    expect(versions).toHaveLength(SHOWN);
    expect(versions[0]).toBe("0.4.42");
    expect(versions).not.toContain("0.4.43");
    expect(out).not.toContain("plugin-");
    // the tag heads the list even before its release exists
    const first = doc(render(TEMPLATE, { tag: "v0.5.0", hub: HUB, repo: "r", releases: [] }));
    expect(all(first, "release")[0].attrs.version).toBe("0.5.0");
  });
});
