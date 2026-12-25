/*
 * The company page's price chart (specs/fundamentals-view.md REQ-FUND-VIEW-007): the year-end prices and the
 * current price as one line of labelled points, on a value axis from 0. Drawn as SVG, coloured by the theme (CSS).
 */
import { For, Show } from "solid-js";
import { periodLabel } from "../../data/company-page";
import { numberText } from "../../i18n/format";
import { translate, translateWith } from "../../i18n/translator";

const W = 1000;
const H = 250;
const LEFT = 60;
const RIGHT = 960;
const TOP = 30;
const BOTTOM = 210;

/** A round axis step giving about 5 lines up to `max`. */
export function axisStep(max: number): number {
  if (!(max > 0)) return 1;
  const raw = max / 5;
  const mag = 10 ** Math.floor(Math.log10(raw));
  const n = raw / mag;
  return (n <= 1 ? 1 : n <= 2 ? 2 : n <= 2.5 ? 2.5 : n <= 5 ? 5 : 10) * mag;
}

export function PriceHistoryChart(props: { prices: { period: string; price: number }[]; now: number | null }) {
  const points = () => [
    ...props.prices.map((p) => ({ label: periodLabel(p.period), price: p.price })),
    ...(props.now !== null ? [{ label: translate("Now"), price: props.now }] : []),
  ];
  const step = () => axisStep(Math.max(0, ...points().map((p) => p.price)));
  const top = () => Math.max(step(), Math.ceil(Math.max(0, ...points().map((p) => p.price)) / step()) * step());
  const ticks = () => Array.from({ length: Math.round(top() / step()) + 1 }, (_, i) => i * step());
  const y = (v: number) => BOTTOM - (Math.max(0, v) / top()) * (BOTTOM - TOP);
  const x = (i: number) => {
    const n = points().length;
    return n <= 1 ? (LEFT + RIGHT) / 2 : LEFT + 35 + (i * (RIGHT - LEFT - 35)) / (n - 1);
  };
  const caption = () => {
    const p = props.prices;
    return p.length
      ? translateWith("Year-end price, {0} to {1}, and the current price (₹)", periodLabel(p[0].period), periodLabel(p[p.length - 1].period))
      : translate("The current price (₹)");
  };
  const digits = (v: number) => numberText(v, { minimumFractionDigits: 2, maximumFractionDigits: 2 });

  return (
    <>
      <div class="ot-company-card-head">
        <h2>{translate("Price")}</h2>
        <span class="ot-company-caption">{caption()}</span>
      </div>
      <svg class="ot-company-chart" viewBox={`0 0 ${W} ${H}`} role="img" aria-label={caption()}>
        <For each={ticks()}>
          {(t) => (
            <>
              <path class="grid" d={`M${LEFT} ${y(t)}H${RIGHT}`} />
              <text class="axis" x={LEFT - 10} y={y(t) + 4} text-anchor="end">{numberText(t)}</text>
            </>
          )}
        </For>
        <Show when={points().length > 1}>
          <path class="line" d={points().map((p, i) => `${i ? "L" : "M"}${x(i).toFixed(1)} ${y(p.price).toFixed(1)}`).join(" ")} />
        </Show>
        <For each={points()}>
          {(p, i) => (
            <g classList={{ "is-now": i() === points().length - 1 && props.now !== null }}>
              <circle class="dot" cx={x(i())} cy={y(p.price)} r="3" />
              <text class="value" x={x(i())} y={y(p.price) - 9} text-anchor="middle" data-no-translate>{digits(p.price)}</text>
              <text class="axis" x={x(i())} y={236} text-anchor="middle" data-no-translate>{p.label}</text>
            </g>
          )}
        </For>
      </svg>
    </>
  );
}
