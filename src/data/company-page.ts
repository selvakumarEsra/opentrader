/*
 * The company page's state (specs/fundamentals-view.md REQ-FUND-VIEW-003): which company is open in the chart's
 * place, if any, and the hub address check and value formats the page and Settings share.
 */
import { createSignal } from "solid-js";
import { dateText, numberText } from "../i18n/format";
import { translateWith } from "../i18n/translator";

/** The open company: its listing (`EXCHANGE:SYMBOL`) and the name the screener row gave, shown while it loads. */
export type OpenCompany = { listing: string; name: string };

const [company, setCompany] = createSignal<OpenCompany | null>(null);
export { company as openCompany };

export function openCompanyPage(listing: string, name: string): void {
  setCompany({ listing: listing.toUpperCase(), name });
}

export function closeCompanyPage(): void {
  setCompany(null);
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
