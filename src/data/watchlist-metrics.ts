/*
 * Values of the watchlist's columns read from the screener's market tables: "Rel Vol" (today's volume / the average
 * of the last 10 sessions, the screener's "Rel vol") and the metric columns added from "Add column" (ADR %, average
 * volume, P/E...). The tables load every 10 s only while a watchlist shows such a column; each update reads the shown
 * list's symbols, all fields in one scan per table.
 *
 * A value belongs to the full symbol (specs/upstream-sync.md REQ-UPS-014): a US listing reads the app's US table by
 * its ticker, a symbol of an exchange a data plugin's screener market serves reads that market's table by its full
 * name (an NSE or BSE listing reads the hub's India state when the hub serves India, specs/india-hub-market.md
 * REQ-INHUB-014), and any other (a hub symbol with no such market, futures, forex, a formula, a CSV series) has no
 * value, so NSE:INFY never shows NYSE:INFY's.
 */
import { createEffect, onCleanup, untrack } from "solid-js";
import { createStore, reconcile } from "solid-js/store";
import { commands, type PluginMarket } from "../bindings";
import { countryOfExchange } from "./country-flags";
import { onScreenerUpdate, screenerClose, screenerOpen, screenerScan } from "./screener-api";
import { isSpreadSymbol } from "./spread-symbol";

const OWNER = "watchlist:metrics";
/** Field of "Rel Vol". */
export const RVOL_FIELD = "relative_volume_10d_calc";
/** Field of a row's currency (the unit of its prices and amounts). */
const CURRENCY_FIELD = "currency";
const bare = (s: string) => (s.split(":").pop() ?? s).toUpperCase();
/** The exchanges of the hub's India screener state. */
const HUB_EXCHANGES = ["NSE", "BSE"];

/** The US table: the app's own USA market (no plugin market key). */
const US = "";

/** The table a symbol's values come from ("" the US table, else a plugin market's key) and its row key there; null:
 *  none. `marketOf` names the plugin market serving an exchange. */
export function metricRoute(symbol: string, marketOf: (exchange: string) => string | null): { market: string; key: string } | null {
  const s = symbol.trim().toUpperCase();
  if (!s || isSpreadSymbol(s)) return null;
  const at = s.indexOf(":");
  if (at < 0) return { market: US, key: s };
  const exchange = s.slice(0, at);
  if (countryOfExchange(exchange) === "US") return { market: US, key: bare(s) };
  const market = marketOf(exchange);
  return market ? { market, key: s } : null;
}

type Value = number | string;
/** field -> "<market>|<row key>" -> value. */
const [values, setValues] = createStore<Record<string, Record<string, Value>>>({});
/** The plugin market serving each exchange (upper case), as last read. */
let marketByExchange = new Map<string, string>();
const marketOf = (exchange: string) => marketByExchange.get(exchange) ?? null;
const slot = (market: string, key: string) => `${market}|${key}`;

/** A field's value for a symbol ("NASDAQ:AAPL", "NSE:INFY" or "AAPL"); undefined until (or unless) its table has it.
 *  Reactive. */
export function metricValueOf(field: string, symbol: string): Value | undefined {
  const r = metricRoute(symbol, marketOf);
  return r ? values[field]?.[slot(r.market, r.key)] : undefined;
}

/** Relative volume of a symbol; undefined until the table has it. Reactive. */
export function relativeVolumeOf(symbol: string): number | undefined {
  const v = metricValueOf(RVOL_FIELD, symbol);
  return typeof v === "number" ? v : undefined;
}

/** Currency of a symbol's prices in the table (null when unknown). Reactive. */
export function metricCurrencyOf(symbol: string): string | null {
  const v = metricValueOf(CURRENCY_FIELD, symbol);
  return typeof v === "string" ? v : null;
}

/** The plugin screener markets and the exchanges their plugins serve (none outside the desktop app). */
export async function readMarkets(): Promise<Map<string, string>> {
  const out = new Map<string, string>();
  try {
    // The browser version has no plugins, only the hub's India market (specs/web-build.md REQ-WEBB-023).
    const [markets, status] = await Promise.all([commands.pluginScreenerMarkets(), commands.pluginsStatus().catch(() => ({ plugins: [] as never[] }))]);
    for (const m of markets as PluginMarket[]) {
      // The hub's India market (specs/india-hub-market.md REQ-INHUB-014): NSE and BSE rows, by full ticker.
      if (m.plugin === "hub") {
        for (const e of HUB_EXCHANGES) if (!out.has(e)) out.set(e, m.key);
        continue;
      }
      const p = status.plugins.find((x) => x.manifest.id === m.plugin);
      for (const e of [p?.manifest.exchange, ...(p?.manifest.exchanges ?? [])]) if (e && !out.has(e.toUpperCase())) out.set(e.toUpperCase(), m.key);
    }
  } catch {
    // No plugin markets: the US table only.
  }
  return out;
}

/** A table's scanned rows into `next` (field -> slot -> value): a row the table does not hold, or a value it has not,
 *  leaves no value (the cell shows a dash). */
export function takeRows(next: Record<string, Record<string, Value>>, columns: string[], market: string, rows: { s: string; d: unknown[] }[]): void {
  for (const r of rows) {
    const key = r.s.toUpperCase();
    columns.forEach((f, i) => {
      const v = r.d[i];
      if (typeof v === "number" || (typeof v === "string" && v)) (next[f] ??= {})[slot(market, key)] = v;
    });
  }
}

/** Keep `fields` of `symbols` loaded while any field is asked for (call in a component: stops with it). */
export function useWatchlistMetrics(symbols: () => string[], fields: () => string[]): void {
  let open = false;
  /** The tables opened, by market ("" the US table), and their update listeners. */
  const opened = new Map<string, (() => void) | null>();
  const tablesOf = (routes: { market: string; key: string }[]) => {
    const by = new Map<string, Set<string>>();
    for (const r of routes) by.set(r.market, (by.get(r.market) ?? new Set()).add(r.key));
    return by;
  };
  const read = async () => {
    const wanted = untrack(fields);
    if (!open || !wanted.length) return;
    marketByExchange = await readMarkets();
    const routes = untrack(symbols).map((s) => metricRoute(s, marketOf)).filter((r): r is { market: string; key: string } => r !== null);
    const tables = tablesOf(routes);
    for (const m of tables.keys()) openTable(m);
    const columns = [...new Set([...wanted, CURRENCY_FIELD])];
    const next: Record<string, Record<string, Value>> = Object.fromEntries(columns.map((f) => [f, {}]));
    await Promise.all(
      [...tables].map(async ([market, keys]) => {
        const tickers = [...keys];
        const res = await screenerScan({ columns, filter: [], sort: null, range: [0, tickers.length], tickers }, market || undefined).catch(() => null);
        takeRows(next, columns, market, res?.rows ?? []);
      }),
    );
    setValues(reconcile(next));
  };
  const openTable = (market: string) => {
    if (opened.has(market)) return;
    opened.set(market, null);
    void screenerOpen(OWNER, market || undefined).catch((e) => console.warn("[watchlist] metrics", e));
    void onScreenerUpdate((u) => {
      if (!u.error) void read().catch(() => {});
    }, market || undefined).then((f) => (open && opened.has(market) && !opened.get(market) ? opened.set(market, f) : f()));
  };
  const close = () => {
    open = false;
    for (const [market, off] of opened) {
      off?.();
      void screenerClose(OWNER, market || undefined).catch(() => {});
    }
    opened.clear();
  };
  createEffect(() => {
    const on = fields().length > 0;
    if (on && !open) {
      open = true;
      void read().catch((e) => console.warn("[watchlist] metrics", e));
    } else if (!on && open) {
      close();
    }
  });
  // Another list, symbols added or a column added: read them at once, not at the next update.
  createEffect(() => {
    symbols();
    if (fields().length) void read().catch(() => {});
  });
  onCleanup(() => {
    if (open) close();
  });
}
