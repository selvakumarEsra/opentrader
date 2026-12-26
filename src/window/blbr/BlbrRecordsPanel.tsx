/*
 * Blbr records (specs/blbr.md REQ-BLBR-007): while the Blbr screen is open, the chart's bars under it, where the
 * Strategy Tester report shows, with their BL/BR Trend, Bull, Bear, Bull % and Bear %, oldest first. The rows follow
 * the chart: its symbol, its interval, more history loading, a new bar (read every second from the chart-state
 * registry). The header names the symbol and interval and the latest Trend with its age; "Download as CSV" saves the
 * rows. Its height is dragged at its top edge and kept. After Trend, each bar's RSI (14) with its gain, loss and averages
 * (REQ-BLBR-013): clicking an average highlights the 14 gains (losses) of its window.
 *
 * Only the rows in view are drawn (a chart may hold thousands of bars).
 */
import { For, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount } from "solid-js";
import { Icon } from "../../components/Icon";
import { chartBars, type ChartBar } from "../../data/chart-state-registry";
import { isIntradayInterval } from "../../data/datafeed";
import * as kv from "../../data/kv";
import { saveFile } from "../../data/save-file";
import { numberText } from "../../i18n/format";
import { formatted, translatePlural } from "../../i18n/translator";
import { priceText } from "../../data/screener-format";
import { volumeFormat } from "../../data/volume-format";
import { RECORD_COLUMNS, latestTrend, pickedCells, recordDate, recordsCsv, recordsOf, togglePick, type RsiPick } from "./blbr-records";
import { singleStock } from "../../data/spread-symbol";

const HEIGHT_KEY = "ot:blbr:records-height";
const DEFAULT_HEIGHT = 260;
const MIN_HEIGHT = 120;
const CHART_MIN = 150;
const ROW_H = 24;
const OVERSCAN = 10;

type Props = {
  /** The active chart's symbol (EXCHANGE:TICKER) and interval ("1D", "60"). */
  symbol: string;
  interval: string;
  /** The chart's time zone (IANA): the rows' dates. */
  timeZone: string;
};

export function BlbrRecordsPanel(props: Props) {
  let root!: HTMLElement;
  let scroller!: HTMLDivElement;
  const stored = Number(kv.getItem(HEIGHT_KEY));
  const [height, setHeight] = createSignal(Number.isFinite(stored) && stored >= MIN_HEIGHT ? stored : DEFAULT_HEIGHT);
  const [bars, setBars] = createSignal<readonly ChartBar[]>([]);
  // The chart's bars, read again when they change: a new symbol or interval, older history, a new or moving bar.
  let key = "";
  // A formula is no single stock: no records (specs/upstream-sync.md REQ-UPS-018.A3).
  const stock = () => singleStock(props.symbol);
  const read = () => {
    const b = (stock() && chartBars(stock(), props.interval)) || [];
    const last = b[b.length - 1];
    const k = `${props.symbol}|${props.interval}|${b.length}|${b[0]?.time ?? ""}|${last?.time ?? ""}|${last?.close ?? ""}|${last?.high ?? ""}|${last?.low ?? ""}`;
    if (k === key) return;
    key = k;
    setBars(b.slice());
  };
  onMount(() => {
    read();
    const t = window.setInterval(read, 1000);
    onCleanup(() => window.clearInterval(t));
  });
  createEffect(on(() => [props.symbol, props.interval], read, { defer: true }));

  const records = createMemo(() => recordsOf(bars()));

  // The average whose window is highlighted (REQ-BLBR-013); cleared for another symbol or interval.
  const [picked, setPicked] = createSignal<RsiPick | null>(null);
  createEffect(on(() => [props.symbol, props.interval], () => setPicked(null), { defer: true }));
  const cells = createMemo(() => pickedCells(records(), picked()));
  const inWindow = (index: number, side: RsiPick["side"]) => {
    const c = cells();
    return !!c && c.side === side && index >= c.first && index <= c.last;
  };
  const isPicked = (index: number, side: RsiPick["side"]) => {
    const p = picked();
    return !!p && p.side === side && p.time === records()[index]?.time;
  };
  const pick = (index: number, side: RsiPick["side"]) => setPicked((p) => togglePick(p, { time: records()[index].time, side }));
  const latest = createMemo(() => latestTrend(bars()));
  const intraday = () => isIntradayInterval(props.interval);
  const date = (sec: number) => recordDate(sec, props.timeZone, intraday());

  // Opens scrolled to the newest bar, and again for another symbol or interval.
  const [scrollTop, setScrollTop] = createSignal(0);
  const [viewH, setViewH] = createSignal(200);
  let pinned = true;
  const toBottom = () => {
    if (!scroller) return;
    scroller.scrollTop = scroller.scrollHeight;
    setScrollTop(scroller.scrollTop);
  };
  createEffect(on(() => [props.symbol, props.interval], () => (pinned = true)));
  createEffect(on(records, () => queueMicrotask(() => pinned && toBottom())));
  onMount(() => {
    const ro = new ResizeObserver(() => setViewH(scroller.clientHeight));
    ro.observe(scroller);
    onCleanup(() => ro.disconnect());
  });
  const range = createMemo(() => {
    const n = records().length;
    const first = Math.max(0, Math.floor(scrollTop() / ROW_H) - OVERSCAN);
    const last = Math.min(n - 1, Math.ceil((scrollTop() + viewH()) / ROW_H) + OVERSCAN);
    return { first, last, n };
  });
  const shown = () => {
    const { first, last } = range();
    return records().slice(first, last + 1);
  };

  // Height: drag the top edge; the panel grows upward.
  const maxHeight = () => Math.max(MIN_HEIGHT, (root?.parentElement?.clientHeight ?? 600) - CHART_MIN);
  const beginResize = (e: MouseEvent) => {
    e.preventDefault();
    const startY = e.clientY;
    const startH = height();
    const onMove = (ev: MouseEvent) => setHeight(Math.max(MIN_HEIGHT, Math.min(maxHeight(), startH + (startY - ev.clientY))));
    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
      document.body.style.cursor = "";
      kv.setItem(HEIGHT_KEY, String(height()));
    };
    document.body.style.cursor = "ns-resize";
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  const ticker = () => (stock() ? stock().split(":").pop() ?? stock() : "—");
  const download = () => void saveFile(`${ticker()}_${props.interval}_blbr.csv`, recordsCsv(records(), date));
  const num = (v: number | null) => (v === null ? "" : formatted(numberText(v, { minimumFractionDigits: 2, maximumFractionDigits: 2 })));
  const price = (v: number | null) => (v === null ? "" : formatted(priceText(v)));
  const pct = (v: number | null) => (v === null ? "" : `${num(v)}%`);
  // The row index is an accessor: the cell stays (and keeps focus) when the highlight moves.
  const average = (index: () => number, side: RsiPick["side"], v: number | null) => (
    <td
      classList={{ "blbr-avg": v !== null, "is-picked": isPicked(index(), side) }}
      tabIndex={v === null ? undefined : 0}
      aria-pressed={v === null ? undefined : isPicked(index(), side)}
      onClick={() => v !== null && pick(index(), side)}
      onKeyDown={(e) => {
        if (v !== null && (e.key === "Enter" || e.key === " ")) {
          e.preventDefault();
          pick(index(), side);
        }
      }}
    >
      {price(v)}
    </td>
  );

  return (
    <section ref={root} class="blbr-records" style={{ height: `${height()}px` }} aria-label="Blbr records" data-name="blbr-records">
      <div class="blbr-records-resize" role="separator" aria-orientation="horizontal" onMouseDown={beginResize} />
      <header class="blbr-records-head">
        <span class="blbr-records-title">Blbr records</span>
        <span class="blbr-records-symbol" data-no-translate>{`${ticker()}, ${props.interval}`}</span>
        <Show when={latest()} fallback={<span class="blbr-records-latest">—</span>}>
          {(l) => (
            <span class="blbr-records-latest">
              <span class="blbr-badge" classList={{ "is-up": l().side === 1, "is-down": l().side === -1 }} data-no-translate>{l().label}</span>
              {" · "}
              {l().barsAgo === 0 ? "this bar" : translatePlural(l().barsAgo, { one: "{0} bar ago", other: "{0} bars ago" }, numberText(l().barsAgo))}
            </span>
          )}
        </Show>
        <span class="blbr-records-spacer" />
        <button type="button" class="blbr-records-btn" title="Download as CSV" aria-label="Download as CSV" disabled={!records().length} onClick={download}>
          <Icon name="st-trades-download-csv" size={18} />
          <span>Download as CSV</span>
        </button>
      </header>
      <div
        ref={scroller}
        class="blbr-records-scroll"
        onScroll={() => {
          setScrollTop(scroller.scrollTop);
          pinned = scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - ROW_H;
        }}
      >
        <table class="blbr-records-table">
          <thead>
            <tr>
              <For each={RECORD_COLUMNS}>{(c) => <th scope="col">{c}</th>}</For>
            </tr>
          </thead>
          <tbody>
            <tr class="blbr-spacer" style={{ height: `${range().first * ROW_H}px` }} />
            <For each={shown()}>
              {(r, j) => {
                const i = () => range().first + j();
                return (
                <tr classList={{ "is-signal": !!r.label }}>
                  <td data-no-translate>{date(r.time)}</td>
                  <td>{price(r.open)}</td>
                  <td>{price(r.high)}</td>
                  <td>{price(r.low)}</td>
                  <td>{price(r.close)}</td>
                  <td>{r.volume === null ? "" : formatted(volumeFormat(r.volume, 2))}</td>
                  <td>
                    <Show when={r.label}>
                      <span class="blbr-badge" classList={{ "is-up": r.side === 1, "is-down": r.side === -1 }} data-no-translate>{r.label}</span>
                    </Show>
                  </td>
                  <td>{num(r.rsi)}</td>
                  <td classList={{ "is-window": inWindow(i(), "gain") }}>{price(r.gain)}</td>
                  <td classList={{ "is-window": inWindow(i(), "loss") }}>{price(r.loss)}</td>
                  {average(i, "gain", r.avgGain)}
                  {average(i, "loss", r.avgLoss)}
                  <td>{price(r.bull)}</td>
                  <td>{price(r.bear)}</td>
                  <td>{pct(r.bullPct)}</td>
                  <td>{pct(r.bearPct)}</td>
                </tr>
                );
              }}
            </For>
            <tr class="blbr-spacer" style={{ height: `${Math.max(0, range().n - range().last - 1) * ROW_H}px` }} />
          </tbody>
        </table>
        <Show when={!records().length}>
          <div class="blbr-records-empty">No bars on the chart</div>
        </Show>
      </div>
    </section>
  );
}
