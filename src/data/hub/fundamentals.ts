/*
 * The company page's and the Markets list's reads of the owner's hub (specs/fundamentals-view.md REQ-FUND-VIEW-014):
 *
 *   companyFundamentals(listing)  a company's raw fundamentals (REQ-FUND-VIEW-002)
 *   fundamentalsCompanies()       the companies with stored fundamentals (REQ-FUND-VIEW-011)
 *
 * Desktop: the Rust commands, which send the session's token while signed in and the pasted one only while signed
 * out (src-tauri/src/hub.rs). Browser version: the web server's hub relay (`/hub/v1/…`, hubFetch), which attaches the
 * visitor's session token; the page holds none. Both give the same outcomes: the data, or a HubFailure.
 */
import { commands, type HubFailure, type HubFundamentals, type HubListedCompany } from "../../bindings";
import { settings } from "../../window/header/app-settings/store";
import { hubFetch, hubSession, isHubWeb } from "./session";

export type Read<T> = { ok: true; data: T } | { ok: false; failure: HubFailure };

const fail = (code: string, detail: string | null = null): { ok: false; failure: HubFailure } => ({ ok: false, failure: { code, detail } });

/**
 * The outcome of a hub answer that is not a success, as src-tauri/src/hub.rs `failure_of` maps it, plus the web
 * server's own answers: 401 (no session, or the hub ended it) is `signed_out`, its 502 `unreachable` is the hub down.
 */
export function failureOf(status: number, body: string): HubFailure {
  let err: { code?: string; message?: string } | null = null;
  try {
    const v = JSON.parse(body) as { error?: unknown };
    if (v && typeof v.error === "object" && v.error) err = v.error as { code?: string; message?: string };
  } catch {
    err = null;
  }
  const code = err?.code ?? null;
  if (status === 401) return { code: "signed_out", detail: null };
  if (status === 404 && code === "not_found") return { code: "no_data", detail: null };
  if (status === 404 && code === "market_not_enabled") return { code: "market_not_enabled", detail: null };
  if (status === 502 && code === "unreachable") return { code: "unavailable", detail: "hub not reachable" };
  const detail = code ? (err?.message ? `${status} ${code}: ${err.message}` : `${status} ${code}`) : `HTTP ${status}`;
  return { code: "unavailable", detail };
}

async function getJson<T>(path: string): Promise<Read<T>> {
  let r: Response;
  try {
    r = await hubFetch(path);
  } catch {
    return fail("unavailable", "hub not reachable");
  }
  const body = await r.text().catch(() => "");
  if (r.status !== 200) return { ok: false, failure: failureOf(r.status, body) };
  try {
    return { ok: true, data: JSON.parse(body) as T };
  } catch (e) {
    return fail("unavailable", `unreadable answer: ${e instanceof Error ? e.message : String(e)}`);
  }
}

/** How long a company's answer is reused in the browser version (the desktop's memo is in Rust): REQ-FUND-VIEW-002.A3. */
export const FRESH_MS = 30 * 60 * 1000;
const memo = new Map<string, { at: number; data: HubFundamentals }>();

/** Forget the browser version's answers (another account signed in). */
export function forgetFundamentals(): void {
  memo.clear();
}

/** A company's raw fundamentals, `listing` as `EXCHANGE:SYMBOL`. */
export async function companyFundamentals(listing: string, now: () => number = Date.now): Promise<Read<HubFundamentals>> {
  const l = listing.trim().toUpperCase();
  if (!isHubWeb()) {
    const r = await commands.hubCompanyFundamentals(settings.hubAddress, l);
    return r.status === "ok" ? { ok: true, data: r.data } : { ok: false, failure: r.error };
  }
  // Per account: an owner and a non-owner in turn do not share answers.
  const key = `${hubSession().userId ?? hubSession().email ?? ""}|${l}`;
  const kept = memo.get(key);
  if (kept && now() - kept.at < FRESH_MS) return { ok: true, data: kept.data };
  const r = await getJson<HubFundamentals>(`/v1/listings/${encodeURIComponent(l)}/fundamentals/company`);
  if (r.ok) {
    // The hub sends listing_id as a number; the page keeps it as text, as the desktop's command gives it.
    r.data = { ...r.data, listing_id: String(r.data.listing_id), exchanges: r.data.exchanges ?? [] };
    memo.set(key, { at: now(), data: r.data });
  }
  return r;
}

/** The companies with stored fundamentals, for the Markets dialog. */
export async function fundamentalsCompanies(): Promise<Read<HubListedCompany[]>> {
  if (!isHubWeb()) {
    const r = await commands.hubFundamentalsCompanies(settings.hubAddress);
    return r.status === "ok" ? { ok: true, data: r.data } : { ok: false, failure: r.error };
  }
  const r = await getJson<{ companies: HubListedCompany[] }>("/v1/fundamentals/companies");
  return r.ok ? { ok: true, data: r.data.companies.map((c) => ({ ...c, exchanges: c.exchanges ?? [] })) } : r;
}
