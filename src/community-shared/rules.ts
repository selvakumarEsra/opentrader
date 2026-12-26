/*
 * What the Community's views show, decided apart from the views so the site and the panel agree
 * (specs/hub-community.md REQ-COMC-009, -012, -015, -016).
 */
import { CommunityError } from "../data/community/api";

/** A thumb is shown pressed: never on the reader's own post or reply (REQ-COMC-009.A3). */
export const thumbOn = (own: boolean, on: boolean): boolean => !own && on;

/** A post whose chart its author may change: an idea keeps its own, like its levels; a backtest's come with it
 *  (REQ-COMC-012.A2). */
export const chartEditable = (type: string): boolean => type !== "idea" && type !== "backtest" && type !== "suggestion";

/** What `/p/<id>/edit` says to someone who is not the post's author (REQ-COMC-012.A3). */
export const notAuthorText = (signedIn: boolean): string => (signedIn ? "Only its author can edit this post." : "Sign in to edit your post.");

/** A post's picture has its snapshot caption only when it carries a chart (REQ-COMC-016.A1). */
export const snapshotCaption = (post: { chart?: unknown | null }, caption = true): boolean => caption && !!post.chart;

/** A backtest card's tags: what each value is, then the value (REQ-COMC-015.A1). */
export function backtestTags(b: {
  timeframe: string;
  period: string;
  stocks: number;
  pooled?: { long_trades?: number; short_trades?: number } | null;
}): { label: string; value: string }[] {
  const p = b.pooled;
  const sides = p ? (p.long_trades && p.short_trades ? "Long & short" : p.long_trades ? "Long only" : "Short only") : null;
  return [
    { label: "Timeframe", value: b.timeframe },
    { label: "Period", value: b.period },
    { label: "Stocks", value: String(b.stocks) },
    ...(sides ? [{ label: "Trades", value: sides }] : []),
  ];
}

/** A stock of a backtest whose file the hub doesn't have (REQ-COMC-015.A3): said in place, the page stays. */
export const stockMissing = (e: unknown): boolean => e instanceof CommunityError && e.status === 404;

/** A list's "nothing yet" text is shown only once the hub answered with no item (REQ-COMC-017): not while it loads. */
export const emptyState = (list: readonly unknown[] | undefined | null): boolean => Array.isArray(list) && list.length === 0;
