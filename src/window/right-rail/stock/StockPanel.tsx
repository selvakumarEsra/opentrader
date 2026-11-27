/*
 * The Stock panel (specs/stock-panel.md): the active chart's stock as moomoo shows it. Its header (quote and
 * valuation values, REQ-STOCK-002), the extended-hours and futures lines (REQ-STOCK-003), the news lines
 * (REQ-STOCK-004), and the Quotes, Money Flow, Analysis and Sectors tabs. Values come from the symbol's data plugin
 * (data/stock-detail.ts); the live quote (data/quotes.ts) moves the price, change, high, low and volume between reads.
 */
import { For, Match, Show, Switch, createEffect, createMemo, createSignal, on, onCleanup } from "solid-js";
import { getTickerInfo } from "../../../data/datafeed";
import { quoteFor } from "../../../data/quotes";
import { clearSubscription, setSubscription } from "../../../data/subscriptions";
import { isUnsupported, quoteDetail, type QuoteDetail } from "../../../data/stock-detail";
import * as kv from "../../../data/kv";
import { StockHeader } from "./StockHeader";
import { StockNews } from "./StockNews";
import { QuotesTab } from "./QuotesTab";
import { MoneyFlowTab } from "./MoneyFlowTab";
import { AnalysisTab } from "./AnalysisTab";
import { SectorsTab } from "./SectorsTab";
import "./stock-panel.css";
import { isSpreadSymbol } from "../../../data/spread-symbol";

type Props = {
  symbol?: string;
  onSymbolSelect: (symbol: string) => void;
};

/** How often the plugin's quote detail is read again while shown: the values `data.quote` doesn't move (turnover,
 *  average price, ratios) stay within this of the plugin's. */
export const DETAIL_EVERY_MS = 5_000;
const TAB_KEY = "ot:stock:tab";
const TABS = [
  { id: "quotes", label: "Quotes" },
  { id: "flow", label: "Money Flow" },
  { id: "analysis", label: "Analysis" },
  { id: "sectors", label: "Sectors" },
] as const;
type TabId = (typeof TABS)[number]["id"];

/** The detail with the live quote's newer values over it. */
export function withLive(d: QuoteDetail | null, live: { last: number; dayHigh: number | null; dayLow: number | null; volume: number | null; receivedMs: number } | undefined, readMs: number): QuoteDetail | null {
  if (!d || !live || live.receivedMs < readMs) return d;
  return {
    ...d,
    price: live.last,
    high: live.dayHigh != null ? Math.max(live.dayHigh, d.high ?? -Infinity) : d.high != null ? Math.max(d.high, live.last) : null,
    low: live.dayLow != null ? Math.min(live.dayLow, d.low ?? Infinity) : d.low != null ? Math.min(d.low, live.last) : null,
    volume: live.volume ?? d.volume,
  };
}

export function StockPanel(props: Props) {
  // A formula is no single stock: the panel shows its no-symbol state (specs/upstream-sync.md REQ-UPS-018.A3).
  const symbol = () => { const s = props.symbol?.toUpperCase() ?? ""; return isSpreadSymbol(s) ? "" : s; };
  const [detail, setDetail] = createSignal<QuoteDetail | null>(null);
  const [readMs, setReadMs] = createSignal(0);
  const [error, setError] = createSignal<string | null>(null);
  const [name, setName] = createSignal("");
  const saved = kv.getItem(TAB_KEY);
  const [tab, setTab] = createSignal<TabId>(TABS.some((t) => t.id === saved) ? (saved as TabId) : "quotes");
  createEffect(() => kv.setItem(TAB_KEY, tab()));

  // The live quote of the symbol, while the panel shows it.
  createEffect(() => setSubscription("stock-panel", symbol() ? [symbol()] : []));
  onCleanup(() => clearSubscription("stock-panel"));

  createEffect(
    on(symbol, (sym) => {
      setDetail(null);
      setError(null);
      setName("");
      if (!sym) return;
      let alive = true;
      getTickerInfo(sym).then((i) => alive && setName(i.name ?? "")).catch(() => {});
      const read = () =>
        quoteDetail(sym)
          .then((d) => {
            if (!alive) return;
            setDetail(d);
            setReadMs(Date.now());
            setError(null);
          })
          .catch((e: unknown) => {
            if (!alive) return;
            setError(isUnsupported(e) ? "unsupported" : e instanceof Error ? e.message : String(e));
          });
      read();
      const timer = setInterval(() => document.visibilityState === "visible" && read(), DETAIL_EVERY_MS);
      onCleanup(() => {
        alive = false;
        clearInterval(timer);
      });
    }),
  );

  const shown = createMemo(() => withLive(detail(), symbol() ? quoteFor(symbol()) : undefined, readMs()));
  const plugin = () => symbol().split(":")[0] ?? "";

  return (
    <div class="stock-panel" data-testid="stock-panel">
      <Show when={symbol()} fallback={<div class="stock-empty">Open a chart to see its stock.</div>}>
        <StockHeader symbol={symbol()} name={name()} detail={shown()} error={error()} plugin={plugin()} />
        <StockNews symbol={symbol()} />
        <div class="stock-tabs" role="tablist">
          <For each={TABS}>
            {(t) => (
              <button type="button" role="tab" class="stock-tab" classList={{ "is-active": tab() === t.id }} aria-selected={tab() === t.id} onClick={() => setTab(t.id)}>
                {t.label}
              </button>
            )}
          </For>
        </div>
        <div class="stock-tab-body">
          <Switch>
            <Match when={tab() === "quotes"}>
              <QuotesTab symbol={symbol()} prevClose={shown()?.prevClose ?? null} onOpen={props.onSymbolSelect} />
            </Match>
            <Match when={tab() === "flow"}>
              <MoneyFlowTab symbol={symbol()} />
            </Match>
            <Match when={tab() === "analysis"}>
              <AnalysisTab symbol={symbol()} floatShares={shown()?.floatShares ?? null} />
            </Match>
            <Match when={tab() === "sectors"}>
              <SectorsTab symbol={symbol()} onOpen={props.onSymbolSelect} />
            </Match>
          </Switch>
        </div>
      </Show>
    </div>
  );
}
