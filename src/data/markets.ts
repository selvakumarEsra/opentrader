/*
 * The Markets dialog (specs/fundamentals-view.md REQ-FUND-VIEW-011): the main menu's Markets lists, per market, the
 * companies the owner's hub has fundamentals for; a company's name opens its company page.
 */
import { createSignal } from "solid-js";
import type { HubListedCompany } from "../bindings";

const [open, setOpen] = createSignal(false);
export { open as marketsOpen };
export const openMarkets = () => setOpen(true);
export const closeMarkets = () => setOpen(false);

/** The markets the dialog offers: India, the one market the hub stores fundamentals for. */
export const MARKETS = [{ id: "IN", title: "India", flag: "scr-flag-in" }] as const;

/** The companies whose name or symbol holds every word of the query, in the hub's order (by name). */
export function filterCompanies(list: readonly HubListedCompany[], query: string): HubListedCompany[] {
  const words = query.trim().toUpperCase().split(/\s+/).filter(Boolean);
  if (!words.length) return [...list];
  return list.filter((c) => {
    const text = `${c.company_name} ${c.listing}`.toUpperCase();
    return words.every((w) => text.includes(w));
  });
}
