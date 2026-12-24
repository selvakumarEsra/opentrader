/*
 * REQ-FUND-002: Settings › Company data and the Company page's notice. The Rust side's own tests
 * (src-tauri/src/company_data.rs) check the keychain, the real HTTP client's single request and its error mapping;
 * here the Tauri commands are stood in for by the same contract, against a stubbed fetch standing in for the hub
 * (a hub per origin that counts its requests; an origin with no hub fails like a closed port), and what the tab and
 * the page show is checked.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { CompanyDataSettings, HubError } from "../../../../bindings";

/** The backend as company_data.rs behaves: the settings file (URL + has_token), the credential store, the hub. */
const backend = vi.hoisted(() => ({
  file: { base_url: "", has_token: false } as { base_url: string; has_token: boolean },
  keychain: new Map<string, string>(),
  /** Every value a command handed back to the webview. */
  returned: [] as unknown[],
}));

/** One GET to the hub with the token, mapped as hub_get does. */
async function hubGet(url: string, token: string): Promise<{ ok: true; body: string } | { ok: false; error: HubError }> {
  let resp: Response;
  try {
    resp = await fetch(url, { headers: { Authorization: `Bearer ${token}` } });
  } catch {
    return { ok: false, error: { kind: "unreachable" } };
  }
  const body = await resp.text();
  if (resp.status === 401) return { ok: false, error: { kind: "token_refused" } };
  if (resp.status === 404) return { ok: false, error: { kind: "no_data" } };
  if (!resp.ok) return { ok: false, error: { kind: "other", message: `the hub answered ${resp.status}` } };
  return { ok: true, body };
}

function connection(): { base: string; token: string } | null {
  const token = backend.keychain.get("company-data-token");
  return backend.file.base_url && backend.file.has_token && token ? { base: backend.file.base_url, token } : null;
}

const ret = <T>(v: T): T => {
  backend.returned.push(structuredClone(v));
  return v;
};

vi.mock("../../../../bindings", () => ({
  commands: {
    getCompanyDataSettings: async (): Promise<CompanyDataSettings> => ret({ ...backend.file }),
    setCompanyDataSettings: async (baseUrl: string, token: string | null) => {
      if (token !== null) {
        if (token) backend.keychain.set("company-data-token", token);
        else backend.keychain.delete("company-data-token");
      }
      backend.file = { base_url: baseUrl.trim().replace(/\/+$/, ""), has_token: backend.keychain.has("company-data-token") };
      return ret({ status: "ok" as const, data: { ...backend.file } });
    },
    testCompanyData: async () => {
      const c = connection();
      if (!c) return ret({ status: "error" as const, error: { kind: "not_set_up" } as HubError });
      const r = await hubGet(`${c.base}/v1/instruments?q=NIFTY&limit=1`, c.token);
      return ret(r.ok ? { status: "ok" as const, data: null } : { status: "error" as const, error: r.error });
    },
    fetchCompany: async (symbol: string) => {
      const c = connection();
      if (!c) return ret({ status: "error" as const, error: { kind: "not_set_up" } as HubError });
      const [exchange, sym] = symbol.split(":");
      const found = await hubGet(`${c.base}/v1/instruments?q=${encodeURIComponent(sym)}&exchange=${exchange}&limit=20`, c.token);
      if (!found.ok) return ret({ status: "error" as const, error: found.error });
      const r = await hubGet(`${c.base}/v1/listings/${encodeURIComponent(symbol)}/fundamentals/company`, c.token);
      return ret(r.ok ? { status: "ok" as const, data: r.body } : { status: "error" as const, error: r.error });
    },
  },
  events: {},
}));

const kvWrites = vi.hoisted(() => ({ setItem: vi.fn(), removeItem: vi.fn() }));
vi.mock("../../../../data/kv", () => ({ ...kvWrites, getItem: () => null }));

const { createCompanyDataForm } = await import("../company-data-form");
const { companyDataNotice, fetchCompanyData } = await import("../../../company/company-data");

type Stub = { url: string; requests: () => number; close: () => Promise<void> };

/** The stub hubs by origin. The stubbed fetch answers from them and fails, as a closed port does, for any other origin. */
const hubs = new Map<string, { status: number; count: number }>();
let nextHub = 0;
vi.stubGlobal("fetch", async (input: string | URL) => {
  const hub = hubs.get(new URL(String(input)).origin);
  if (!hub) throw new TypeError("fetch failed: connection refused");
  hub.count += 1;
  return new Response(JSON.stringify({ error: hub.status }), { status: hub.status, headers: { "Content-Type": "application/json" } });
});

/** A hub answering every request with `status`, counting them. */
async function stubHub(status: number): Promise<Stub> {
  const url = `http://127.0.0.1:${40000 + nextHub++}`;
  const hub = { status, count: 0 };
  hubs.set(url, hub);
  return { url, requests: () => hub.count, close: async () => void hubs.delete(url) };
}

/** An origin no hub answers any more. */
async function closedPort(): Promise<string> {
  const s = await stubHub(200);
  await s.close();
  return s.url;
}

/** A token of `n` characters from a seeded generator: letters, digits, punctuation, spaces inside, non-ASCII. */
function token(seed: number): string {
  const chars = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_.~+/=:;\"'\\{}[] éü€中🔑";
  let x = seed * 2654435761 + 1;
  const next = () => ((x = (x * 1103515245 + 12345) % 2147483648) / 2147483648);
  const n = 8 + Math.floor(next() * 120);
  let s = "";
  for (let i = 0; i < n; i++) s += [...chars][Math.floor(next() * [...chars].length)];
  return `T${s.trim()}Z`;
}

beforeEach(() => {
  backend.file = { base_url: "", has_token: false };
  backend.keychain.clear();
  backend.returned = [];
  kvWrites.setItem.mockClear();
  kvWrites.removeItem.mockClear();
});

describe("REQ-FUND-002 Settings › Company data", () => {
  async function reqFund002A1() {
    for (let seed = 1; seed <= 200; seed++) {
      const t = token(seed);
      backend.returned = [];
      const form = createCompanyDataForm();
      await form.load();
      form.setBaseUrl("https://hub.example.com/");
      form.setToken(t);
      await form.save();
      // In the credential store…
      expect(backend.keychain.get("company-data-token")).toBe(t.trim());
      // …and not in the settings file, in anything handed back to the webview, in the form, or in kv.
      expect(JSON.stringify(backend.file)).not.toContain(t.trim());
      const reopened = createCompanyDataForm();
      await reopened.load();
      for (const v of backend.returned) expect(JSON.stringify(v)).not.toContain(t.trim());
      expect(form.token()).toBe("");
      expect(reopened.token()).toBe("");
      expect(reopened.hasToken()).toBe(true);
      expect(reopened.baseUrl()).toBe("https://hub.example.com");
    }
    expect(kvWrites.setItem).not.toHaveBeenCalled();
    expect(kvWrites.removeItem).not.toHaveBeenCalled();
  }
  it("REQ-FUND-002.A1: a saved token is in the keychain only, never in kv, the settings file or a value the webview gets", reqFund002A1);

  let stubs: Stub[] = [];
  afterEach(async () => {
    await Promise.all(stubs.map((s) => s.close()));
    stubs = [];
  });

  async function reqFund002A2() {
    const cases: [number | "closed", string][] = [
      [401, "The token was refused."],
      [404, "No company data for this stock."],
      ["closed", "The hub is unreachable."],
    ];
    for (const [answer, message] of cases) {
      const stub = answer === "closed" ? null : await stubHub(answer);
      if (stub) stubs.push(stub);
      const url = stub ? stub.url : await closedPort();
      // Test in Settings: one request, the message on the tab.
      const form = createCompanyDataForm();
      form.setBaseUrl(url);
      form.setToken("owner-token");
      await form.test();
      expect(form.status()).toEqual({ ok: false, text: message });
      if (stub) expect(stub.requests()).toBe(1);
      // The Company page: one request, the same message.
      const load = await fetchCompanyData("NSE:POLYCAB");
      expect(load.status).toBe("error");
      if (load.status === "error") expect(companyDataNotice(load.error)).toEqual({ message, settingsTab: null });
      if (stub) expect(stub.requests()).toBe(2);
    }
  }
  it("REQ-FUND-002.A2: a 401, a 404 and a closed port each show their message after exactly one request", reqFund002A2);

  async function reqFund002A3() {
    const stub = await stubHub(200);
    stubs.push(stub);
    // No URL, no token; then a URL with no token.
    for (const url of ["", stub.url]) {
      backend.file = { base_url: url, has_token: false };
      const load = await fetchCompanyData("BSE:506906");
      expect(load).toEqual({ status: "error", error: { kind: "not_set_up" } });
      if (load.status === "error") {
        expect(companyDataNotice(load.error)).toEqual({ message: "Company data is not set up.", settingsTab: "company-data" });
      }
    }
    expect(stub.requests()).toBe(0);
  }
  it("REQ-FUND-002.A3: with no URL or token the page shows \"not set up\" with a link to Settings › Company data and makes no request", reqFund002A3);
});
