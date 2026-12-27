import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

// The desktop's Rust commands (src-tauri/src/hub.rs): what they were asked, and their answer.
const rust = vi.hoisted(() => ({ calls: [] as string[], answer: { status: "error", error: { code: "signed_out", detail: null } } as unknown }));
vi.mock("../../../bindings", () => ({
  commands: {
    hubCompanyFundamentals: async (address: string, listing: string) => {
      rust.calls.push(`company ${address} ${listing}`);
      return rust.answer;
    },
    hubFundamentalsCompanies: async (address: string) => {
      rust.calls.push(`companies ${address}`);
      return rust.answer;
    },
  },
  events: { hubSessionChanged: { listen: async () => () => {} } },
}));
vi.mock("../../kv", () => ({ getItem: () => null, setItem: () => {}, removeItem: () => {}, onExternalChange: () => () => {} }));

import { setSettings } from "../../../window/header/app-settings/store";
import { companyFundamentals, failureOf, forgetFundamentals, FRESH_MS, fundamentalsCompanies } from "../fundamentals";

const ABB = {
  listing_id: 129575320062787584,
  exchanges: ["NSE", "BSE"],
  as_of: "2026-12-26T08:41:48Z",
  companies: [{ basis: "consolidated", company_name: "ABB INDIA LTD", face_value: 2, current_price: 5600, market_cap: 160414.64, as_of: "2026-12-26T08:41:48Z" }],
  financials: { consolidated: { results_annual: [{ item: "sales", period_end: "2025-12-31", value: 12000.5, unit: "inr_crore" }] } },
};
const json = (status: number, body: unknown) => new Response(typeof body === "string" ? body : JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

// specs/fundamentals-view.md REQ-FUND-VIEW-014.A3: the browser version reads through its web server's relay, with no
// token, and maps each answer to its outcome.
async function reqFundView014A3() {
  vi.stubEnv("MODE", "web");
  const answers: Record<string, Response> = {
    "/hub/v1/listings/NSE%3AABB/fundamentals/company": json(200, ABB),
    "/hub/v1/listings/NSE%3ANOSUCH/fundamentals/company": json(404, { error: { code: "not_found", message: "no fundamentals for this listing" } }),
    "/hub/v1/listings/US%3AAAPL/fundamentals/company": json(404, { error: { code: "market_not_enabled", message: "x" } }),
    "/hub/v1/listings/NSE%3AOUT/fundamentals/company": json(401, { error: { code: "missing_session", message: "sign in to the market data hub" } }),
    "/hub/v1/listings/NSE%3ADOWN/fundamentals/company": json(502, { error: { code: "unreachable", message: "hub not reachable" } }),
    "/hub/v1/fundamentals/companies": json(200, { companies: [{ listing: "NSE:ABB", company_name: "ABB INDIA LTD", bases: ["consolidated"], market_cap: 1, as_of: "x" }] }),
  };
  const fetchMock = vi.fn(async (url: string) => answers[url]?.clone() ?? json(500, "{}"));
  vi.stubGlobal("fetch", fetchMock);
  const ok = await companyFundamentals("nse:abb");
  expect(ok.ok && ok.data.companies[0].company_name).toBe("ABB INDIA LTD");
  expect(ok.ok && typeof ok.data.listing_id).toBe("string");
  const [url, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit];
  expect(url).toBe("/hub/v1/listings/NSE%3AABB/fundamentals/company");
  expect(new Headers(init.headers).get("Authorization")).toBeNull();
  expect(init.credentials).toBe("same-origin");
  const code = async (l: string) => {
    const r = await companyFundamentals(l);
    return r.ok ? "ok" : `${r.failure.code}${r.failure.detail ? ` ${r.failure.detail}` : ""}`;
  };
  expect(await code("NSE:NOSUCH")).toBe("no_data");
  expect(await code("US:AAPL")).toBe("market_not_enabled");
  expect(await code("NSE:OUT")).toBe("signed_out");
  expect(await code("NSE:DOWN")).toBe("unavailable hub not reachable");
  const list = await fundamentalsCompanies();
  expect(list.ok && list.data.map((c) => [c.listing, c.exchanges])).toEqual([["NSE:ABB", []]]);
  expect(rust.calls).toEqual([]);
}

// REQ-FUND-VIEW-002.A3 in the browser version: a fresh answer is reused, a stale one asked again.
async function reusesAFreshAnswer() {
  vi.stubEnv("MODE", "web");
  const fetchMock = vi.fn(async () => json(200, ABB));
  vi.stubGlobal("fetch", fetchMock);
  let t = 1_000;
  await companyFundamentals("NSE:ABB", () => t);
  await companyFundamentals("NSE:ABB", () => t);
  expect(fetchMock).toHaveBeenCalledTimes(1);
  t += FRESH_MS;
  await companyFundamentals("NSE:ABB", () => t);
  expect(fetchMock).toHaveBeenCalledTimes(2);
}

// specs/fundamentals-view.md REQ-FUND-VIEW-014.A1: the desktop asks its Rust commands (which choose the session's
// token or the pasted one) and makes no request of its own.
async function reqFundView014A1() {
  const fetchMock = vi.fn();
  vi.stubGlobal("fetch", fetchMock);
  setSettings("hubAddress", "https://hub.example");
  const r = await companyFundamentals("nse:abb");
  expect(!r.ok && r.failure.code).toBe("signed_out");
  rust.answer = { status: "ok", data: [] };
  expect(await fundamentalsCompanies()).toEqual({ ok: true, data: [] });
  expect(rust.calls).toEqual(["company https://hub.example NSE:ABB", "companies https://hub.example"]);
  expect(fetchMock).not.toHaveBeenCalled();
}

describe("the company page's hub reads", () => {
  beforeEach(() => {
    rust.calls = [];
    rust.answer = { status: "error", error: { code: "signed_out", detail: null } };
    forgetFundamentals();
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.unstubAllEnvs();
  });
  it("REQ-FUND-VIEW-014.A3: the browser version reads through its web server", reqFundView014A3);
  it("REQ-FUND-VIEW-002.A3: the browser version reuses a fresh answer", reusesAFreshAnswer);
  it("REQ-FUND-VIEW-014.A1: the desktop reads through its Rust commands", reqFundView014A1);
  it("maps the hub's other refusals to unavailable with their code", () => {
    expect(failureOf(403, '{"error":{"code":"market_not_allowed","message":"x"}}')).toEqual({ code: "unavailable", detail: "403 market_not_allowed: x" });
    expect(failureOf(500, "oops")).toEqual({ code: "unavailable", detail: "HTTP 500" });
  });
});
