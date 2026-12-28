/*
 * Who prices a new public idea (hub REQ-COM-023, REQ-COMC-020). The hub prices an idea on an Indian listing from its
 * Market API. On any other listing it has no price, so it takes the price the author states (`ref_price`), marks the
 * idea `price_source: "client"` and never settles it: the idea stays pending, then ends untriggered after its expiry,
 * outside the track record.
 */
import { CommunityError, type Idea } from "../data/community/api";
import { translateWith } from "../i18n/translator";

/** The exchanges of the hub's Market API (the hub's `DefaultIndianExchanges`): the hub prices ideas on these. */
export const HUB_PRICED_EXCHANGES: readonly string[] = ["NSE", "BSE", "NFO", "BFO", "CDS", "BCD", "MCX"];

/** The highest price an author can state (the hub's `maxStatedPrice`). */
export const MAX_STATED_PRICE = 10_000_000;

const STATED_PRICE_RULE = "The price now is a number above 0 and at most 10,000,000.";

/** Whether the hub prices an idea on this ticker ("NSE:ABB" or its community "t:NSE:ABB"). */
export function hubPricesTicker(ticker: string): boolean {
  const exchange = ticker.trim().toUpperCase().replace(/^T:/, "").split(":")[0];
  return HUB_PRICED_EXCHANGES.includes(exchange);
}

/** An idea whose price its author stated: shown "not tracked", never settled. */
export const clientPriced = (i: Pick<Idea, "price_source">): boolean => i.price_source === "client";

/** What is wrong with a stated price now, or null when the hub takes it. */
export function statedPriceError(price: number | null | undefined): string | null {
  return price == null || !Number.isFinite(price) || price <= 0 || price > MAX_STATED_PRICE ? STATED_PRICE_RULE : null;
}

/** The hub's refusal of a new idea in plain words: no price (503), a stated price it refused (400); else its text. */
export function ideaErrorText(e: unknown, ticker: string): string {
  if (e instanceof CommunityError) {
    if (e.status === 503 && /^No price/i.test(e.message)) return translateWith("No price for {0} right now, so the idea can't be tracked. Try again later.", ticker);
    if (e.status === 400 && e.message.includes("ref_price")) return STATED_PRICE_RULE;
  }
  return e instanceof Error ? e.message : String(e);
}
