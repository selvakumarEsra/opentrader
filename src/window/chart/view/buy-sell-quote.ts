/*
 * The bid and ask the chart's Buy / Sell buttons show (upstream 11a3d824): the connected broker's quote of the
 * chart's symbol; without one, an Indian symbol's best bid and ask from the owner's market data hub
 * (specs/india-hub-market.md REQ-INHUB-008). A side not above 0 is no quote: no spread is shown from it.
 */
import { isIndianSymbol } from "../../../data/india-symbols";

type Quote = { symbol?: string; bid: number | null | undefined; ask: number | null | undefined };

const valid = (p: number | null | undefined): p is number => p != null && Number.isFinite(p) && p > 0;

export function buySellQuote(symbol: string | null | undefined, broker: Quote | null | undefined, hub: Quote | null | undefined): { bid: number; ask: number } | null {
  const sym = (symbol ?? "").toUpperCase();
  if (broker && broker.bid != null && broker.ask != null && (broker.symbol ?? "").toUpperCase() === sym) return { bid: broker.bid, ask: broker.ask };
  if (hub && isIndianSymbol(sym) && valid(hub.bid) && valid(hub.ask)) return { bid: hub.bid, ask: hub.ask };
  return null;
}
