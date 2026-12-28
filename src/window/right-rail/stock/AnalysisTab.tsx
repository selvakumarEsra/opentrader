/*
 * The Stock panel's Analysis tab (REQ-STOCK-007): a US stock's daily short volume (the short share of FINRA-reported
 * volume, its average, the previous close, and short volume by venue) and its short interest (as a share of the float,
 * the close at each report, short interest, average daily volume and days to cover). From FINRA's public data
 * (src-tauri/src/short_data.rs); for US stocks only.
 */
import { translateWith } from "../../../i18n/translator";
import { For, Show, createEffect, createMemo, createSignal, on, onCleanup } from "solid-js";
import { getBarsBefore } from "../../../data/datafeed";
import { US_ONLY, compact, fixed, percent, shortInterest, shortVolume, type ShortInterest, type ShortVolume } from "../../../data/stock-detail";
import { cleanBars, type Bar } from "./price-summary";
import { serverNow } from "../../../data/server-clock";

const W = 440;
const H = 150;
const HB = 90;
const L = 46;
const R = 46;

/** The close of the last daily bar on or before `date` (YYYY-MM-DD), or before it for "previous close". */
export function closeOn(bars: readonly Bar[], date: string, before = false): number | null {
  const t = Date.parse(`${date}T00:00:00Z`) / 1000;
  let c: number | null = null;
  for (const b of bars) {
    if (before ? b.time >= t : b.time > t + 86_399) break;
    c = b.close;
  }
  return c;
}

const errorText = (e: unknown): string => (e instanceof Error ? (e.message === US_ONLY ? "Short data is for US stocks only." : e.message) : String(e));

export function AnalysisTab(props: { symbol: string; floatShares: number | null }) {
  const [vol, setVol] = createSignal<ShortVolume | null>(null);
  const [interest, setInterest] = createSignal<ShortInterest[] | null>(null);
  const [daily, setDaily] = createSignal<Bar[]>([]);
  const [volNote, setVolNote] = createSignal<string | null>("Loading…");
  const [intNote, setIntNote] = createSignal<string | null>("Loading…");

  createEffect(
    on(
      () => props.symbol,
      (sym) => {
        setVol(null);
        setInterest(null);
        setVolNote("Loading…");
        setIntNote("Loading…");
        let alive = true;
        shortVolume(sym)
          .then((v) => {
            if (!alive) return;
            setVol(v);
            setVolNote(v.days.length ? null : "FINRA has no short volume of this stock.");
          })
          .catch((e) => alive && setVolNote(errorText(e)));
        shortInterest(sym)
          .then((v) => {
            if (!alive) return;
            setInterest(v);
            setIntNote(v.length ? null : "FINRA has no short interest report of this stock.");
          })
          .catch((e) => alive && setIntNote(errorText(e)));
        getBarsBefore(sym, "1D", Math.floor(serverNow(sym) / 1000) + 86_400, "ETH", 740)
          .then((rows) => alive && setDaily(cleanBars(rows)))
          .catch(() => alive && setDaily([]));
        onCleanup(() => (alive = false));
      },
    ),
  );

  return (
    <div class="stock-analysis">
      <div class="stock-section-head" title="FINRA's daily short sale volume: the trades reported to FINRA's facilities (off-exchange), marked short, against all of them.">
        Daily Short Volume <span class="stock-info" aria-hidden="true">ⓘ</span>
      </div>
      <Show when={!volNote()} fallback={<div class="stock-note">{volNote()}</div>}>
        <Show when={vol()}>{(v) => <ShortVolumeChart vol={v()} daily={daily()} />}</Show>
      </Show>
      <div class="stock-section-head" title="FINRA's short interest: the shares sold short and not yet bought back, reported twice a month. Days to cover: short interest ÷ average daily volume.">
        Short Interest <span class="stock-info" aria-hidden="true">ⓘ</span>
      </div>
      <Show when={!intNote()} fallback={<div class="stock-note">{intNote()}</div>}>
        <Show when={interest()}>{(i) => <ShortInterestChart reports={i()} daily={daily()} floatShares={props.floatShares} />}</Show>
      </Show>
    </div>
  );
}

function ShortVolumeChart(props: { vol: ShortVolume; daily: Bar[] }) {
  const g = createMemo(() => {
    const d = props.vol.days;
    const pct = d.map((x) => (x.short / x.total) * 100);
    const avg = pct.reduce((a, b) => a + b, 0) / pct.length;
    const plo = Math.min(...pct, avg);
    const phi = Math.max(...pct, avg);
    const closes = d.map((x) => closeOn(props.daily, x.date, true));
    const cv = closes.filter((c): c is number => c != null);
    const chi = cv.length ? Math.max(...cv) : 1;
    const clo = cv.length ? Math.min(...cv) : 0;
    const step = (W - L - R) / d.length;
    const x = (i: number) => L + i * step + step / 2;
    const y = (p: number) => 6 + ((phi - p) / Math.max(1e-9, phi - plo)) * (H - 12);
    const cy = (c: number) => 6 + ((chi - c) / Math.max(1e-9, chi - clo)) * (H - 12);
    const vmax = Math.max(1, ...d.map((x) => x.nasdaqShort + x.nyseShort));
    const by = (v: number) => (v / vmax) * (HB - 4);
    const line = (vals: (number | null)[], f: (v: number) => number) =>
      vals.map((v, i) => (v == null ? "" : `${x(i)},${f(v)}`)).filter(Boolean).join(" ");
    return { d, pct, avg, plo, phi, chi, clo, cv, step, x, y, by, vmax, pctLine: line(pct, y), closeLine: line(closes, cy) };
  });
  const day = (s: string) => new Intl.DateTimeFormat("en-US", { month: "short", day: "numeric", timeZone: "UTC" }).format(new Date(`${s}T00:00:00Z`));
  return (
    <>
      <svg class="stock-svg" viewBox={`0 0 ${W} ${H + HB + 18}`} role="img" aria-label="Daily short volume">
        <text x={2} y={12} class="stock-axis">{percent(g().phi)}</text>
        <text x={2} y={g().y(g().avg) + 4} class="stock-axis">{percent(g().avg)}</text>
        <text x={2} y={H - 2} class="stock-axis">{percent(g().plo)}</text>
        <line x1={L} x2={W - R} y1={g().y(g().avg)} y2={g().y(g().avg)} class="sv-avg" />
        <polyline points={g().closeLine} class="sv-close" />
        <polyline points={g().pctLine} class="sv-pct" />
        <Show when={g().cv.length}>
          <text x={W} y={12} class="stock-axis" text-anchor="end">{fixed(g().chi, 1)}</text>
          <text x={W} y={H - 2} class="stock-axis" text-anchor="end">{fixed(g().clo, 1)}</text>
        </Show>
        <For each={g().d}>
          {(x, i) => {
            const bw = Math.max(1, g().step * 0.7);
            const base = H + HB;
            return (
              <>
                <rect x={g().x(i()) - bw / 2} width={bw} y={base - g().by(x.nasdaqShort)} height={g().by(x.nasdaqShort)} class="sv-nasdaq" />
                <rect x={g().x(i()) - bw / 2} width={bw} y={base - g().by(x.nasdaqShort) - g().by(x.nyseShort)} height={g().by(x.nyseShort)} class="sv-nyse" />
              </>
            );
          }}
        </For>
        <text x={2} y={H + 14} class="stock-axis">{compact(g().vmax)}</text>
        <text x={L} y={H + HB + 14} class="stock-axis">{day(g().d[0].date)}</text>
        <text x={W - R} y={H + HB + 14} class="stock-axis" text-anchor="end">{day(g().d[g().d.length - 1].date)}</text>
      </svg>
      <div class="stock-legend">
        <span class="legend-sv-pct">Short Vol %</span>
        <span class="legend-sv-avg">Avg Daily Short Vol %</span>
        <span class="legend-sv-close">Prev Close</span>
        <span class="legend-sv-nasdaq">Nasdaq</span>
        <span class="legend-sv-nyse">NYSE</span>
      </div>
      <Show when={props.vol.unread}>
        <div class="stock-muted">{translateWith("FINRA's file of {0} could not be read; the days kept are shown.", props.vol.unread ?? "")}</div>
      </Show>
    </>
  );
}

function ShortInterestChart(props: { reports: ShortInterest[]; daily: Bar[]; floatShares: number | null }) {
  const g = createMemo(() => {
    const r = props.reports;
    const share = r.map((x) => (props.floatShares ? (x.shortInterest / props.floatShares) * 100 : null));
    const sv = share.filter((v): v is number => v != null);
    const shi = sv.length ? Math.max(...sv) : 1;
    const slo = sv.length ? Math.min(...sv) : 0;
    const closes = r.map((x) => closeOn(props.daily, x.date));
    const cv = closes.filter((c): c is number => c != null);
    const chi = cv.length ? Math.max(...cv) : 1;
    const clo = cv.length ? Math.min(...cv) : 0;
    const step = (W - L - R) / r.length;
    const x = (i: number) => L + i * step + step / 2;
    const y = (v: number) => 6 + ((shi - v) / Math.max(1e-9, shi - slo)) * (H - 12);
    const cy = (c: number) => 6 + ((chi - c) / Math.max(1e-9, chi - clo)) * (H - 12);
    const bmax = Math.max(1, ...r.flatMap((x) => [x.shortInterest, x.avgDailyVolume ?? 0]));
    const by = (v: number) => (v / bmax) * (HB / 2 - 2);
    const dmax = Math.max(1e-9, ...r.map((x) => x.daysToCover ?? 0));
    const dy = (v: number) => H + HB - 4 - (v / dmax) * (HB - 8);
    const line = (vals: (number | null)[], f: (v: number) => number) =>
      vals.map((v, i) => (v == null ? "" : `${x(i)},${f(v)}`)).filter(Boolean).join(" ");
    return {
      r, shi, slo, chi, clo, sv, cv, step, x, by, bmax,
      shareLine: line(share, y),
      closeLine: line(closes, cy),
      daysLine: line(r.map((x) => x.daysToCover), dy),
    };
  });
  const day = (s: string) => new Intl.DateTimeFormat("en-US", { month: "short", year: "2-digit", timeZone: "UTC" }).format(new Date(`${s}T00:00:00Z`));
  const mid = H + HB / 2;
  return (
    <>
      <svg class="stock-svg" viewBox={`0 0 ${W} ${H + HB + 18}`} role="img" aria-label="Short interest">
        <Show when={g().sv.length} fallback={<text x={L} y={14} class="stock-axis">Short interest % of float needs the float from the data plugin.</text>}>
          <text x={2} y={12} class="stock-axis">{percent(g().shi)}</text>
          <text x={2} y={H - 2} class="stock-axis">{percent(g().slo)}</text>
        </Show>
        <polyline points={g().closeLine} class="si-close" />
        <polyline points={g().shareLine} class="si-pct" />
        <Show when={g().cv.length}>
          <text x={W} y={12} class="stock-axis" text-anchor="end">{fixed(g().chi, 1)}</text>
          <text x={W} y={H - 2} class="stock-axis" text-anchor="end">{fixed(g().clo, 1)}</text>
        </Show>
        <For each={g().r}>
          {(x, i) => {
            const bw = Math.max(1, g().step * 0.7);
            return (
              <>
                <rect x={g().x(i()) - bw / 2} width={bw} y={mid - g().by(x.shortInterest)} height={g().by(x.shortInterest)} class="si-bar" />
                <rect x={g().x(i()) - bw / 2} width={bw} y={mid} height={g().by(x.avgDailyVolume ?? 0)} class="si-adv" />
              </>
            );
          }}
        </For>
        <polyline points={g().daysLine} class="si-days" />
        <text x={2} y={H + 12} class="stock-axis">{compact(g().bmax)}</text>
        <text x={L} y={H + HB + 14} class="stock-axis">{day(g().r[0].date)}</text>
        <text x={W - R} y={H + HB + 14} class="stock-axis" text-anchor="end">{day(g().r[g().r.length - 1].date)}</text>
      </svg>
      <div class="stock-legend">
        <span class="legend-si-pct">Short Interest %</span>
        <span class="legend-si-close">Close</span>
        <span class="legend-si-bar">Short Interest</span>
        <span class="legend-si-adv">Avg Daily Volume</span>
        <span class="legend-si-days">Days to Cover</span>
      </div>
      <div class="stock-muted">
        {translateWith("Latest ({0}): {1} short, {2} days to cover.", g().r[g().r.length - 1].date, compact(g().r[g().r.length - 1].shortInterest), fixed(g().r[g().r.length - 1].daysToCover))}
      </div>
    </>
  );
}
