/*
 * The Indian exchanges (specs/india-plugins.md INDIA-DOC): their symbols are served by a data plugin or the owner's
 * market data hub (specs/india-hub-market.md), and read the hub's time (REQ-INHUB-007).
 */
export const INDIAN_EXCHANGES: readonly string[] = ["NSE", "BSE", "NFO", "BFO", "MCX", "CDS", "BCD"];

/** Whether `symbol` ("NSE:RELIANCE", "nse:nifty_50", "NSE:XYZ~20190315") is on an Indian exchange. */
export function isIndianSymbol(symbol: string | null | undefined): boolean {
  const at = symbol?.indexOf(":") ?? -1;
  return at > 0 && INDIAN_EXCHANGES.includes(symbol!.slice(0, at).trim().toUpperCase());
}
