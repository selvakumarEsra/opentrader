/*
 * The Stock panel's Quotes tab (REQ-STOCK-005): a small chart of the stock over a range (candles, volume with its
 * 5-bar average, the range's high and low, a change-% scale), and the day's trades as Ticks or a Summary by price.
 * Trades are the newest the plugin keeps (1000 from moomoo) when the tab opens, and every trade after that.
 */
import { translateWith } from "../../../i18n/translator";
import { SelectControl } from "../../../components/form/Select";
import { For, Show, createEffect, createMemo, createSignal, on, onCleanup } from "solid-js";
import { getBarsBefore } from "../../../data/datafeed";
import { quoteFor } from "../../../data/quotes";
import { compact, fixed, isUnsupported, onTrades, percent, priceDigits, recentTrades, watchTrades, type Trade } from "../../../data/stock-detail";
import { timeText, zoneOf } from "./StockHeader";
import {
  RANGES,
  cleanBars,
  daysOf,
  group,
  mergeTrades,
  rangeStart,
  sizesOf,
  sortRows,
  summarize,
  volumeAverage,
  withLivePrice,
  type Bar,
  type BarSize,
  type Range,
  type SummaryKey,
} from "./price-summary";
import { serverNow } from "../../../data/server-clock";

type Props = { symbol: string; prevClose: number | null; onOpen: (symbol: string) => void };

export function QuotesTab(props: Props) {
  return (
    <div class="stock-quotes">
      <MiniChart symbol={props.symbol} onOpen={props.onOpen} />
      <Trades symbol={props.symbol} prevClose={props.prevClose} />
    </div>
  );
}

// ── Small chart ──────────────────────────────────────────────────────────────

const W = 440;
const H_PRICE = 150;
const H_VOL = 70;
const GAP = 18;
const LEFT = 52;

function MiniChart(props: { symbol: string; onOpen: (symbol: string) => void }) {
  const [range, setRange] = createSignal<Range>("1Y");
  const [size, setSize] = createSignal<BarSize>("D");
  const [bars, setBars] = createSignal<Bar[]>([]);
  const [state, setState] = createSignal<"loading" | "ok" | "error">("loading");
  const [zoom, setZoom] = createSignal(1);

  createEffect(
    on([() => props.symbol, range, size], ([sym, r, s]) => {
      if (!sizesOf(r).includes(s)) {
        setSize(sizesOf(r)[0]);
        return;
      }
      setState("loading");
      setZoom(1);
      let alive = true;
      const now = Math.floor(serverNow(sym) / 1000);
      const res = s === "1" ? "1" : s === "5" ? "5" : "1D";
      getBarsBefore(sym, res, now + 86_400, "ETH", daysOf(r, now))
        .then((rows) => {
          if (!alive) return;
          let list = cleanBars(rows);
          const start = rangeStart(r, now, list);
          list = list.filter((b) => b.time >= start);
          if (s === "W" || s === "M") list = group(list, s);
          setBars(list);
          setState("ok");
        })
        .catch(() => alive && setState("error"));
      onCleanup(() => (alive = false));
    }),
  );

  const live = createMemo(() => withLivePrice(bars(), quoteFor(props.symbol)?.last));
  const shown = createMemo(() => {
    const all = live();
    const n = Math.max(10, Math.round(all.length / zoom()));
    return all.slice(Math.max(0, all.length - n));
  });
  const geo = createMemo(() => {
    const b = shown();
    if (b.length === 0) return null;
    const hi = Math.max(...b.map((x) => x.high));
    const lo = Math.min(...b.map((x) => x.low));
    const vmax = Math.max(1, ...b.map((x) => x.volume));
    const step = (W - LEFT) / b.length;
    const base = b[0].open || b[0].close;
    const y = (p: number) => (hi === lo ? H_PRICE / 2 : 6 + ((hi - p) / (hi - lo)) * (H_PRICE - 12));
    const vy = (v: number) => H_PRICE + GAP + H_VOL - (v / vmax) * H_VOL;
    const x = (i: number) => LEFT + i * step + step / 2;
    const hiAt = b.findIndex((q) => q.high === hi);
    const loAt = b.findIndex((q) => q.low === lo);
    const ticks = [hi, (hi + lo) / 2, lo].map((p) => ({ y: y(p), text: percent(((p - base) / base) * 100) }));
    return { b, hi, lo, vmax, step, y, vy, x, hiAt, loAt, ticks, avg: volumeAverage(b) };
  });
  const digits = () => priceDigits(bars()[bars().length - 1]?.close);
  const dateOf = (t: number) =>
    new Intl.DateTimeFormat("en-US", { timeZone: zoneOf(props.symbol).tz, month: "short", year: "numeric" }).format(new Date(t * 1000));

  return (
    <div class="stock-chart">
      <div class="stock-chart-bar">
        <For each={RANGES}>
          {(r) => (
            <button type="button" class="stock-chip" classList={{ "is-active": range() === r }} onClick={() => setRange(r)}>
              {r}
            </button>
          )}
        </For>
        <SelectControl
          class="stock-select"
          ariaLabel="Bar size"
          value={size()}
          options={sizesOf(range())}
          data
          labelOf={(s) => (s === "1" ? "1m" : s === "5" ? "5m" : s)}
          onPick={(v) => setSize(v as BarSize)}
        />
        <span class="stock-spacer" />
        <button type="button" class="stock-icon-btn" aria-label="Zoom in" onClick={() => setZoom((z) => Math.min(8, z * 1.5))}>＋</button>
        <button type="button" class="stock-icon-btn" aria-label="Zoom out" onClick={() => setZoom((z) => Math.max(1, z / 1.5))}>－</button>
      </div>
      <Show when={geo()} fallback={<div class="stock-note">{state() === "error" ? "The bars could not be read." : state() === "loading" ? "Loading…" : "No bars."}</div>}>
        {(g) => (
          <svg class="stock-svg" viewBox={`0 0 ${W} ${H_PRICE + GAP + H_VOL + 16}`} onDblClick={() => props.onOpen(props.symbol)} role="img" aria-label={`${props.symbol} chart`}>
            <For each={g().ticks}>
              {(t) => (
                <>
                  <line x1={LEFT} x2={W} y1={t.y} y2={t.y} class="stock-grid-line" />
                  <text x={2} y={t.y + 4} class="stock-axis">{t.text}</text>
                </>
              )}
            </For>
            <For each={g().b}>
              {(b, i) => {
                const up = b.close >= b.open;
                const bw = Math.max(1, g().step * 0.7);
                return (
                  <g class={up ? "stock-up" : "stock-down"}>
                    <line x1={g().x(i())} x2={g().x(i())} y1={g().y(b.high)} y2={g().y(b.low)} />
                    <rect x={g().x(i()) - bw / 2} width={bw} y={Math.min(g().y(b.open), g().y(b.close))} height={Math.max(1, Math.abs(g().y(b.open) - g().y(b.close)))} />
                    <rect x={g().x(i()) - bw / 2} width={bw} y={g().vy(b.volume)} height={H_PRICE + GAP + H_VOL - g().vy(b.volume)} />
                  </g>
                );
              }}
            </For>
            <polyline
              class="stock-ma"
              points={g()
                .avg.map((v, i) => (v == null ? "" : `${g().x(i)},${g().vy(v)}`))
                .filter(Boolean)
                .join(" ")}
            />
            <text x={Math.min(W - 60, g().x(g().hiAt) + 4)} y={g().y(g().hi) + 10} class="stock-mark">{fixed(g().hi, digits())}</text>
            <text x={Math.min(W - 60, g().x(g().loAt) + 4)} y={g().y(g().lo) - 2} class="stock-mark">{fixed(g().lo, digits())}</text>
            <text x={2} y={H_PRICE + GAP + 10} class="stock-axis">{compact(g().vmax)}</text>
            <text x={LEFT} y={H_PRICE + GAP + H_VOL + 13} class="stock-axis">{dateOf(g().b[0].time)}</text>
            <text x={W} y={H_PRICE + GAP + H_VOL + 13} class="stock-axis" text-anchor="end">{dateOf(g().b[g().b.length - 1].time)}</text>
          </svg>
        )}
      </Show>
    </div>
  );
}

// ── Ticks and Summary ────────────────────────────────────────────────────────

const LIST_MAX = 200;

function Trades(props: { symbol: string; prevClose: number | null }) {
  const [view, setView] = createSignal<"ticks" | "summary">("ticks");
  const [trades, setTrades] = createSignal<Trade[]>([]);
  const [note, setNote] = createSignal<string | null>("Loading…");
  const [shownCount, setShownCount] = createSignal(LIST_MAX);
  const [sortKey, setSortKey] = createSignal<SummaryKey>("price");
  const [desc, setDesc] = createSignal(true);

  createEffect(
    on(
      () => props.symbol,
      (sym) => {
        setTrades([]);
        setNote("Loading…");
        setShownCount(LIST_MAX);
        let alive = true;
        watchTrades(sym);
        const stop = onTrades((s, list) => {
          if (alive && s.toUpperCase() === sym) setTrades((k) => mergeTrades(k, list));
        });
        recentTrades(sym)
          .then((list) => {
            if (!alive) return;
            setTrades((k) => mergeTrades(list, k));
            setNote(null);
          })
          .catch((e: unknown) => alive && setNote(isUnsupported(e) ? "This symbol's data plugin gives no trades." : e instanceof Error ? e.message : String(e)));
        onCleanup(() => {
          alive = false;
          stop();
        });
      },
    ),
  );
  onCleanup(() => watchTrades(null));

  const newestFirst = createMemo(() => [...trades()].reverse().slice(0, shownCount()));
  const rows = createMemo(() => sortRows(summarize(trades()), sortKey(), desc()));
  const since = () => (trades().length ? timeText(trades()[0].timeMs / 1000, props.symbol, false) : "");
  const digits = () => priceDigits(trades()[trades().length - 1]?.price);
  const dirClass = (d: number) => (d > 0 ? "is-up" : d < 0 ? "is-down" : "is-flat");
  const sortBy = (k: SummaryKey) => {
    if (sortKey() === k) setDesc((d) => !d);
    else {
      setSortKey(k);
      setDesc(true);
    }
  };
  const head = (k: SummaryKey, label: string) => (
    <button type="button" class="stock-th" classList={{ "is-sorted": sortKey() === k }} onClick={() => sortBy(k)}>
      {label}
      {sortKey() === k ? (desc() ? " ↓" : " ↑") : ""}
    </button>
  );
  const time = (ms: number) =>
    new Intl.DateTimeFormat("en-US", { timeZone: zoneOf(props.symbol).tz, hour: "2-digit", minute: "2-digit", second: "2-digit", hourCycle: "h23" }).format(new Date(ms));

  return (
    <div class="stock-trades">
      <div class="stock-chart-bar">
        <button type="button" class="stock-chip" classList={{ "is-active": view() === "ticks" }} onClick={() => setView("ticks")}>Ticks</button>
        <button type="button" class="stock-chip" classList={{ "is-active": view() === "summary" }} onClick={() => setView("summary")}>Summary</button>
        <span class="stock-spacer" />
        <Show when={since()}>
          <span class="stock-muted">{translateWith("Since {0}", since())}</span>
        </Show>
      </div>
      <Show when={!note()} fallback={<div class="stock-note">{note()}</div>}>
        <Show
          when={view() === "ticks"}
          fallback={
            <div class="stock-summary" role="table">
              <div class="stock-summary-row is-head" role="row">
                {head("price", "Price")}
                {head("buy", "Active Buy")}
                {head("sell", "Active Sell")}
                {head("size", "Size")}
                <span />
                {head("pct", "% Vol")}
              </div>
              <For each={rows()}>
                {(r) => (
                  <div class="stock-summary-row" role="row">
                    <span class={props.prevClose == null ? "" : r.price > props.prevClose ? "is-up" : r.price < props.prevClose ? "is-down" : ""}>{fixed(r.price, digits())}</span>
                    <span class="is-up">{compact(r.buy)}</span>
                    <span class="is-down">{compact(r.sell)}</span>
                    <span>{compact(r.size)}</span>
                    <span class="stock-split" aria-hidden="true">
                      <i class="b" style={{ width: `${(r.buy / r.size) * 100}%` }} />
                      <i class="s" style={{ width: `${(r.sell / r.size) * 100}%` }} />
                      <i class="n" style={{ width: `${(r.neutral / r.size) * 100}%` }} />
                    </span>
                    <span>{percent(r.pct)}</span>
                  </div>
                )}
              </For>
            </div>
          }
        >
          <div
            class="stock-ticks"
            onScroll={(e) => {
              const el = e.currentTarget;
              if (el.scrollTop + el.clientHeight > el.scrollHeight - 40 && shownCount() < trades().length) setShownCount((n) => n + LIST_MAX);
            }}
          >
            <For each={newestFirst()}>
              {(t) => (
                <div class="stock-tick" data-testid="stock-tick">
                  <span class="stock-muted">{time(t.timeMs)}</span>
                  <span class="stock-tick-flag">{t.special ? "x" : ""}</span>
                  <span class={props.prevClose == null ? "" : t.price > props.prevClose ? "is-up" : t.price < props.prevClose ? "is-down" : ""}>{fixed(t.price, digits())}</span>
                  <span class="stock-tick-size">{compact(t.volume)}</span>
                  <span class={`stock-dir ${dirClass(t.direction)}`} aria-label={t.direction > 0 ? "buy" : t.direction < 0 ? "sell" : "neutral"}>◆</span>
                </div>
              )}
            </For>
          </div>
        </Show>
      </Show>
    </div>
  );
}
