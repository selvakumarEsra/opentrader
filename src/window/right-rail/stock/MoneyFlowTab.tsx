/*
 * The Stock panel's Money Flow tab (REQ-STOCK-006): the day's in- and outflow by order size as a ring and bars, and
 * the net flow over time: intraday by minute (a line per order size), daily, weekly and monthly (net bars and the
 * close). Read when shown and every minute while the US day (04:00–20:00 ET) runs; nothing is asked while it is closed.
 */
import { translateWith } from "../../../i18n/translator";
import { For, Show, createEffect, createMemo, createSignal, on, onCleanup } from "solid-js";
import { getBarsBefore } from "../../../data/datafeed";
import { compact, fixed, isUnsupported, moneyFlow, percent, type FlowPeriod, type MoneyFlow } from "../../../data/stock-detail";
import { zoneOf } from "./StockHeader";
import { cleanBars, group, type Bar } from "./price-summary";
import { serverNow } from "../../../data/server-clock";

export const FLOW_EVERY_MS = 60_000;
const SIZES = ["xl", "l", "m", "s"] as const;
const SIZE_LABEL = { xl: "XL", l: "L", m: "M", s: "S" } as const;
const PERIODS: { id: FlowPeriod; label: string }[] = [
  { id: "intraday", label: "Intraday" },
  { id: "day", label: "Daily" },
  { id: "week", label: "Weekly" },
  { id: "month", label: "Monthly" },
];

/** The ring's eight shares, inflow XL→S then outflow XL→S, in percent of all money traded. */
export function shares(f: MoneyFlow): { key: string; inflow: boolean; size: (typeof SIZES)[number]; value: number; pct: number }[] {
  const all = SIZES.reduce((t, s) => t + f.inflow[s] + f.outflow[s], 0);
  return [
    ...SIZES.map((s) => ({ key: `in-${s}`, inflow: true, size: s, value: f.inflow[s], pct: all > 0 ? (f.inflow[s] / all) * 100 : 0 })),
    ...SIZES.map((s) => ({ key: `out-${s}`, inflow: false, size: s, value: f.outflow[s], pct: all > 0 ? (f.outflow[s] / all) * 100 : 0 })),
  ];
}

export const totalIn = (f: MoneyFlow) => SIZES.reduce((t, s) => t + f.inflow[s], 0);
export const totalOut = (f: MoneyFlow) => SIZES.reduce((t, s) => t + f.outflow[s], 0);

/** A sum in millions, as moomoo shows money flow ("Unit: M"). */
const millions = (n: number) => fixed(n / 1e6, 2);

export function MoneyFlowTab(props: { symbol: string }) {
  const [period, setPeriod] = createSignal<FlowPeriod>("intraday");
  const [flow, setFlow] = createSignal<MoneyFlow | null>(null);
  const [closes, setCloses] = createSignal<Bar[]>([]);
  const [note, setNote] = createSignal<string | null>("Loading…");

  createEffect(
    on([() => props.symbol, period], ([sym, p]) => {
      setFlow(null);
      setNote("Loading…");
      let alive = true;
      const read = () =>
        moneyFlow(sym, p)
          .then((f) => {
            if (!alive) return;
            setFlow(f);
            setNote(null);
          })
          .catch((e: unknown) => alive && setNote(isUnsupported(e) ? "This symbol's data plugin gives no money flow." : e instanceof Error ? e.message : String(e)));
      read();
      const timer = setInterval(() => {
        const h = Number(new Intl.DateTimeFormat("en-US", { timeZone: zoneOf(sym).tz, hour: "2-digit", hourCycle: "h23" }).format(new Date(serverNow(sym))));
        if (document.visibilityState === "visible" && h >= 4 && h < 20) read();
      }, FLOW_EVERY_MS);
      // The close line of daily, weekly and monthly.
      if (p !== "intraday") {
        const now = Math.floor(serverNow(sym) / 1000);
        getBarsBefore(sym, "1D", now + 86_400, "ETH", p === "day" ? 120 : p === "week" ? 730 : 3650)
          .then((rows) => alive && setCloses(p === "day" ? cleanBars(rows) : group(cleanBars(rows), p === "week" ? "W" : "M")))
          .catch(() => alive && setCloses([]));
      } else setCloses([]);
      onCleanup(() => {
        alive = false;
        clearInterval(timer);
      });
    }),
  );

  return (
    <div class="stock-flow">
      <Show when={!note()} fallback={<div class="stock-note">{note()}</div>}>
        <Show when={flow()}>{(f) => <Overview flow={f()} />}</Show>
      </Show>
      <div class="stock-section-head">Money Flow</div>
      <div class="stock-chart-bar">
        <For each={PERIODS}>
          {(p) => (
            <button type="button" class="stock-chip" classList={{ "is-active": period() === p.id }} onClick={() => setPeriod(p.id)}>
              {p.label}
            </button>
          )}
        </For>
      </div>
      <Show when={flow()}>{(f) => (period() === "intraday" ? <IntradayLines flow={f()} symbol={props.symbol} /> : <NetBars flow={f()} closes={closes()} symbol={props.symbol} />)}</Show>
      <p class="stock-muted stock-footnote">
        Order sizes: XL extra large, L large, M medium, S small orders, as the data plugin sorts them. Inflow is money of trades the buyer started; outflow, the seller.
      </p>
    </div>
  );
}

function Overview(props: { flow: MoneyFlow }) {
  const net = () => totalIn(props.flow) - totalOut(props.flow);
  const parts = createMemo(() => shares(props.flow));
  const max = () => Math.max(1, ...SIZES.flatMap((s) => [props.flow.inflow[s], props.flow.outflow[s]]));
  // The ring: arcs in order around the circle, inflow from the top clockwise.
  const arcs = createMemo(() => {
    let a = -Math.PI / 2;
    const R = 52;
    const r = 34;
    return parts().map((p) => {
      const sweep = (p.pct / 100) * Math.PI * 2;
      const a0 = a;
      const a1 = a + sweep;
      a = a1;
      const big = sweep > Math.PI ? 1 : 0;
      const pt = (rad: number, ang: number) => `${70 + rad * Math.cos(ang)},${64 + rad * Math.sin(ang)}`;
      const mid = (a0 + a1) / 2;
      return {
        ...p,
        d: sweep <= 0 ? "" : `M${pt(R, a0)} A${R},${R} 0 ${big} 1 ${pt(R, a1)} L${pt(r, a1)} A${r},${r} 0 ${big} 0 ${pt(r, a0)} Z`,
        lx: 70 + (R + 14) * Math.cos(mid),
        ly: 64 + (R + 14) * Math.sin(mid),
      };
    });
  });
  return (
    <div class="stock-overview" data-testid="stock-flow-overview">
      <div class="stock-section-head">
        Trade Overview <span class="stock-spacer" /> <span class="stock-muted">Unit: M</span>
      </div>
      <div class={net() >= 0 ? "is-up" : "is-down"}>
        {translateWith(net() >= 0 ? "Net Inflow: {0}" : "Net Outflow: {0}", millions(Math.abs(net())))}
      </div>
      <svg class="stock-ring" viewBox="-30 -10 200 150" role="img" aria-label="Money by order size">
        <For each={arcs()}>
          {(a) => (
            <>
              <path d={a.d} class={`ring-${a.inflow ? "in" : "out"}-${a.size}`} />
              <Show when={a.pct >= 2}>
                <text x={a.lx} y={a.ly} class="stock-axis" text-anchor={a.lx < 70 ? "end" : "start"}>{percent(a.pct)}</text>
              </Show>
            </>
          )}
        </For>
      </svg>
      <div class="stock-flow-totals">
        <span class="is-up">{translateWith("Inflow {0}", millions(totalIn(props.flow)))}</span>
        <span class="is-down">{translateWith("Outflow {0}", millions(totalOut(props.flow)))}</span>
      </div>
      <For each={SIZES}>
        {(s) => (
          <div class="stock-flow-row">
            <span class="is-up">{millions(props.flow.inflow[s])}</span>
            <span class="stock-flow-bar in">
              <i class={`ring-in-${s}`} style={{ width: `${(props.flow.inflow[s] / max()) * 100}%` }} />
            </span>
            <span class="stock-flow-size">{SIZE_LABEL[s]}</span>
            <span class="stock-flow-bar out">
              <i class={`ring-out-${s}`} style={{ width: `${(props.flow.outflow[s] / max()) * 100}%` }} />
            </span>
            <span class="is-down">{millions(props.flow.outflow[s])}</span>
          </div>
        )}
      </For>
    </div>
  );
}

const CW = 440;
const CH = 170;

function IntradayLines(props: { flow: MoneyFlow; symbol: string }) {
  const g = createMemo(() => {
    const pts = props.flow.flow;
    if (pts.length < 2) return null;
    const vals = pts.flatMap((p) => [p.net, ...SIZES.map((s) => p[s])]).filter((v): v is number => v != null);
    const hi = Math.max(0, ...vals);
    const lo = Math.min(0, ...vals);
    const t0 = pts[0].time;
    const t1 = pts[pts.length - 1].time;
    const x = (t: number) => 50 + ((t - t0) / Math.max(1, t1 - t0)) * (CW - 50);
    const y = (v: number) => 6 + ((hi - v) / Math.max(1e-9, hi - lo)) * (CH - 12);
    const line = (k: "net" | (typeof SIZES)[number]) =>
      pts
        .filter((p) => p[k] != null)
        .map((p) => `${x(p.time)},${y(p[k]!)}`)
        .join(" ");
    return { hi, lo, y, line, sizes: SIZES.filter((s) => pts.some((p) => p[s] != null)) };
  });
  return (
    <Show when={g()} fallback={<div class="stock-note">No flow yet today.</div>}>
      {(c) => (
        <>
          <svg class="stock-svg" viewBox={`0 0 ${CW} ${CH}`} role="img" aria-label="Net inflow today">
            <line x1={50} x2={CW} y1={c().y(0)} y2={c().y(0)} class="stock-grid-line" />
            <text x={2} y={12} class="stock-axis">{compact(c().hi)}</text>
            <text x={2} y={CH - 2} class="stock-axis">{compact(c().lo)}</text>
            <Show when={c().sizes.length > 0} fallback={<polyline points={c().line("net")} class="flow-line-net" />}>
              <For each={c().sizes}>{(s) => <polyline points={c().line(s)} class={`flow-line-${s}`} />}</For>
            </Show>
          </svg>
          <div class="stock-legend">
            <For each={c().sizes.length ? c().sizes : (["net"] as const)}>
              {(s) => <span class={`legend-${s}`}>{s === "net" ? "Net inflow" : translateWith("{0} orders", SIZE_LABEL[s as (typeof SIZES)[number]])}</span>}
            </For>
          </div>
        </>
      )}
    </Show>
  );
}

function NetBars(props: { flow: MoneyFlow; closes: Bar[]; symbol: string }) {
  const g = createMemo(() => {
    const pts = props.flow.flow.filter((p) => p.net != null);
    if (pts.length === 0) return null;
    const nets = pts.map((p) => p.net!);
    const m = Math.max(1, ...nets.map(Math.abs));
    const step = (CW - 100) / pts.length;
    const x = (i: number) => 50 + i * step + step / 2;
    const y = (v: number) => CH / 2 - (v / m) * (CH / 2 - 8);
    // The close of each point's period: the last bar that started at or before it.
    const closeAt = (t: number) => {
      let c: number | null = null;
      for (const b of props.closes) {
        if (b.time > t + 86_400 * 31) break;
        if (b.time <= t + 86_400) c = b.close;
      }
      return c;
    };
    const cl = pts.map((p) => closeAt(p.time));
    const cv = cl.filter((v): v is number => v != null);
    const chi = cv.length ? Math.max(...cv) : 1;
    const clo = cv.length ? Math.min(...cv) : 0;
    const cy = (v: number) => 8 + ((chi - v) / Math.max(1e-9, chi - clo)) * (CH - 16);
    const line = cl.map((v, i) => (v == null ? "" : `${x(i)},${cy(v)}`)).filter(Boolean).join(" ");
    return { pts, m, step, x, y, line, chi, clo, cv };
  });
  const dateOf = (t: number) => new Intl.DateTimeFormat("en-US", { timeZone: zoneOf(props.symbol).tz, month: "short", day: "numeric" }).format(new Date(t * 1000));
  return (
    <Show when={g()} fallback={<div class="stock-note">No flow for this period.</div>}>
      {(c) => (
        <>
          <svg class="stock-svg" viewBox={`0 0 ${CW} ${CH + 16}`} role="img" aria-label="Net inflow by period">
            <line x1={50} x2={CW - 50} y1={CH / 2} y2={CH / 2} class="stock-grid-line" />
            <text x={2} y={12} class="stock-axis">{compact(c().m)}</text>
            <text x={2} y={CH / 2 + 4} class="stock-axis">0</text>
            <text x={2} y={CH - 2} class="stock-axis">{compact(-c().m)}</text>
            <For each={c().pts}>
              {(p, i) => (
                <rect
                  x={c().x(i()) - Math.max(1, c().step * 0.35)}
                  width={Math.max(1, c().step * 0.7)}
                  y={Math.min(c().y(p.net!), CH / 2)}
                  height={Math.max(1, Math.abs(c().y(p.net!) - CH / 2))}
                  class={p.net! >= 0 ? "flow-in" : "flow-out"}
                />
              )}
            </For>
            <polyline points={c().line} class="flow-close" />
            <Show when={c().cv.length}>
              <text x={CW} y={12} class="stock-axis" text-anchor="end">{fixed(c().chi, 2)}</text>
              <text x={CW} y={CH - 2} class="stock-axis" text-anchor="end">{fixed(c().clo, 2)}</text>
            </Show>
            <text x={50} y={CH + 13} class="stock-axis">{dateOf(c().pts[0].time)}</text>
            <text x={CW - 50} y={CH + 13} class="stock-axis" text-anchor="end">{dateOf(c().pts[c().pts.length - 1].time)}</text>
          </svg>
          <div class="stock-legend">
            <span class="legend-in">Net Inflow</span>
            <span class="legend-out">Net Outflow</span>
            <span class="legend-close">Close</span>
          </div>
        </>
      )}
    </Show>
  );
}
