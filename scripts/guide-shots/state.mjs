// The app's saved state the captures start from: Indian listings in the chart and the watchlists.
const row = (t, flag) => ({ ticker: `NSE:${t}`, short: t, last: "—", changePercent: "", prePostChange: "", ...(flag ? { flag } : {}) });
export const WATCHLISTS = {
  lists: [
    {
      id: "growth", name: "Growth", flag: null, emoji: null, favorite: true, sort: "default", extras: [],
      groups: [
        { name: "Banks", rows: [row("HDFCBANK"), row("ICICIBANK", "green"), row("SBIN"), row("AXISBANK"), row("KOTAKBANK")] },
        { name: "IT", rows: [row("TCS"), row("INFY", "red"), row("WIPRO")] },
        { name: "Energy", rows: [row("RELIANCE"), row("ONGC"), row("NTPC")] },
        { name: "Baskets", rows: [{ ticker: "NSE:TCS+NSE:INFY", short: "IT pair", name: "IT pair", last: "—", changePercent: "", prePostChange: "" }] },
      ],
    },
    {
      id: "watchlist", name: "Watchlist", flag: null, emoji: null, favorite: false, sort: "default", extras: [],
      groups: [
        { name: "INDEX", rows: [row("NIFTY 50")] },
        { name: "LARGE CAPS", rows: ["RELIANCE", "HDFCBANK", "TCS", "ICICIBANK", "INFY", "BHARTIARTL", "SBIN", "ITC", "LT", "HINDUNILVR"].map((t) => row(t)) },
      ],
    },
  ],
  activeId: "growth", alerts: {}, alertMeta: {}, v: 2,
};
export function tabs(symbol = "NSE:RELIANCE", interval = "1D", extra = {}) {
  return [{ id: "tab-guide", isChart: true, layout: "s", panes: [{ id: "pane-guide", symbol, interval, chartType: "candle", session: "RTH", indicators: ["volume"] }], activePane: 0, numbering: 2,
    sync: { symbol: false, interval: false, crosshair: true, time: false, dateRange: false }, panels: { rail: "base", screener: false, editor: false, journal: false }, watchlist: "growth", ...extra }];
}
export const BASE = {
  "ot:watchlist:lists:v1": WATCHLISTS,
  "ot:tabs:main": tabs(),
  "ot:active-tab:main": "tab-guide",
  "ot:timezone": { label: "Exchange", iana: "Asia/Kolkata" },
  "ot:symbol-flags": { "NSE:ICICIBANK": "green", "NSE:INFY": "red" },
  "ot:sync:enabled": "0",
};
/** Puts `values` in the app's storage (strings as they are, others as JSON) and reloads. */
export async function setState(page, origin, values) {
  if (!page.url().startsWith(origin)) await page.goto(origin + "/", { waitUntil: "domcontentloaded" });
  await page.evaluate((v) => { for (const [k, x] of Object.entries(v)) localStorage.setItem(k, typeof x === "string" ? x : JSON.stringify(x)); }, values);
  await page.reload({ waitUntil: "load" });
}
