/*
 * The company page's entry point (specs/fundamentals-view.md REQ-FUND-VIEW-003): a company opens in a tab of its own,
 * through the window's tabs bound here; and the hub address check, outcome messages and value formats the page and
 * Settings share.
 */
import { dateText, numberText } from "../i18n/format";
import { translateWith } from "../i18n/translator";

/** The company a page shows: its listing (`EXCHANGE:SYMBOL`) and the name the screener row gave, shown while it loads. */
export type OpenCompany = { listing: string; name: string };

let openInTab: ((listing: string, name: string) => void) | null = null;

/** The window's tabs open the company tabs (App binds them once). */
export function bindCompanyTabs(open: (listing: string, name: string) => void): void {
  openInTab = open;
}

/** Open a company's page in its tab (REQ-FUND-VIEW-003.A1, A3). */
export function openCompanyPage(listing: string, name: string): void {
  openInTab?.(listing.toUpperCase(), name);
}

/** The page header's name (REQ-FUND-VIEW-003.A5): the hub's once loaded, the screener row's until then. */
export function companyHeaderName(fetched: string | null | undefined, opened: OpenCompany): string {
  return fetched || opened.name;
}

/** A screener row's name opens the company page in the India market only (REQ-FUND-VIEW-003.A2): `market` is the
 *  screener market's country code. */
export function nameOpensCompany(market: string | null | undefined): boolean {
  return market === "IN";
}

/** What the page says for an outcome of REQ-FUND-VIEW-002 (REQ-FUND-VIEW-003.A4): its text, whether it offers the
 *  hub's Settings section or Sign in (REQ-FUND-VIEW-014), and the hub's reference to show with it. */
export type FailureNote = { text: string; settings: "primary" | "secondary" | null; signIn?: boolean; reference: string | null };

export function failureNote(failure: { code: string; detail?: string | null }): FailureNote {
  switch (failure.code) {
    case "not_configured":
      return { text: "Company fundamentals come from your market data hub. Set its address and token in Settings.", settings: "primary", reference: null };
    case "signed_out":
      return { text: "Sign in to your market data hub to see company fundamentals.", settings: null, signIn: true, reference: null };
    case "token_rejected":
      return { text: "The market data hub refused the token. Replace it in Settings.", settings: "secondary", reference: null };
    case "no_data":
      return { text: "No fundamentals stored for this company yet.", settings: null, reference: null };
    case "market_not_enabled":
      return { text: "Company fundamentals are for Indian companies only.", settings: null, reference: null };
    default:
      return { text: "The market data hub could not give this company's fundamentals.", settings: null, reference: failure.detail ?? null };
  }
}

/**
 * The exchange badges of a company (REQ-FUND-VIEW-012): NSE then BSE, each once, from the hub's `exchanges`. Anything
 * else, and an answer without the field (an older hub), shows none.
 */
export function exchangeBadges(exchanges: readonly string[] | null | undefined): string[] {
  const have = new Set(exchanges ?? []);
  return ["NSE", "BSE"].filter((e) => have.has(e));
}

/** The address the token may be sent to (REQ-FUND-VIEW-001.A3): https, or http on this computer. */
export function hubAddressOk(address: string): boolean {
  try {
    const u = new URL(address.trim());
    const local = ["localhost", "127.0.0.1", "[::1]"].includes(u.hostname);
    return u.protocol === "https:" || (u.protocol === "http:" && local);
  } catch {
    return false;
  }
}

/** "Mar 2026" for a period end (YYYY-MM-DD); "TTM" stays. */
export function periodLabel(period: string): string {
  if (period === "TTM") return period;
  return dateText(Date.parse(`${period}T00:00:00Z`), { month: "short", year: "numeric" }, "UTC");
}

/** dd/mm/yyyy of an ISO time (AGENTS.md: dates shown to the user). */
export function dayText(iso: string): string {
  const t = Date.parse(iso);
  if (!Number.isFinite(t)) return "—";
  const d = new Date(t);
  const two = (n: number) => String(n).padStart(2, "0");
  return `${two(d.getDate())}/${two(d.getMonth() + 1)}/${d.getFullYear()}`;
}

export const DASH = "—";

/** A value in a table: 2 decimals, a percentage as a whole number, days as a whole number. */
export function cellText(v: number | null, kind: "money" | "percent" | "days" | "price"): string {
  if (v === null || !Number.isFinite(v)) return DASH;
  // A value that rounds to zero is written 0, not -0 (a loss's 0 % tax).
  const zeroed = (x: number) => (x === 0 ? 0 : x);
  if (kind === "percent") return `${numberText(zeroed(Math.round(v * 100)))}%`;
  if (kind === "days") return numberText(zeroed(Math.round(v)));
  return numberText(zeroed(Number(v.toFixed(2))), { minimumFractionDigits: 2, maximumFractionDigits: 2 });
}

/** "₹ 10.02 Cr", "₹ -0.29 Cr" (REQ-FUND-VIEW-004). */
export function croreText(v: number | null): string {
  return v === null || !Number.isFinite(v) ? DASH : translateWith("₹ {0} Cr", numberText(v, { minimumFractionDigits: 2, maximumFractionDigits: 2 }));
}

/** "₹ 32.62". */
export function rupeeText(v: number | null): string {
  return v === null || !Number.isFinite(v) ? DASH : `₹ ${numberText(v, { minimumFractionDigits: 2, maximumFractionDigits: 2 })}`;
}
