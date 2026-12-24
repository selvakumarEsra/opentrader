/*
 * The Company page's Price card (specs/fundamentals-view.md REQ-FUND-004), built to specs/fundamentals-view.design.md:
 * a line chart of the stored year-end prices, oldest first, then the current price ("Now"), over a value axis from 0
 * with round gridlines. The geometry is the design's: a 1000 × 250 viewBox, points from x 95 to x 960, the value axis
 * from y 210 (0) to y 30 (its top), gridlines from x 60 to x 960.
 *
 * The prices are those of the basis the page opens on (availableBases()[0], the statement tables' default): the page
 * does not share the tables' basis switch with the card. A year-end price is a market price, the same for both bases.
 */
import { For, Show } from "solid-js";
import { dateText, numberText } from "../../i18n/format";
import { translate, translateWith } from "../../i18n/translator";
import { availableBases, cellText, periodHeader, priceAxis, pricePoints, type PricePoint } from "./derive";
import type { CompanyFundamentals } from "./types";
import "./statement-table.css";

const LEFT = 95;
const RIGHT = 960;
const BOTTOM = 210;
const HEIGHT = 180;

/** "March 2026": a period's month written out, for the chart's description. */
const monthLong = (month: number) =>
  dateText(Date.UTC(Math.floor(month / 12), month % 12, 1), { month: "long", year: "numeric", timeZone: "UTC" });

const at = (n: number) => n.toFixed(1);

export function PriceCard(props: { data: CompanyFundamentals }) {
  const points = (): PricePoint[] => pricePoints(props.data, availableBases(props.data)[0] ?? "consolidated");
  const years = () => points().filter((p): p is { month: number; value: number } => p.month !== null);
  const axis = () => priceAxis(Math.max(0, ...points().map((p) => p.value)));
  const x = (i: number) => {
    const n = points().length;
    return n > 1 ? LEFT + (i * (RIGHT - LEFT)) / (n - 1) : RIGHT;
  };
  const y = (value: number) => BOTTOM - (value * HEIGHT) / axis().top;
  const series = () => points().map((p, i) => `${at(x(i))} ${at(y(p.value))}`).join(" L");

  const caption = () => {
    const ys = years();
    return ys.length
      ? translateWith("Year-end price, {0} to {1}, and the current price (₹)", periodHeader(ys[0].month), periodHeader(ys[ys.length - 1].month))
      : translate("Year-end price and the current price (₹)");
  };
  const description = () => {
    const ys = years();
    return ys.length
      ? translateWith("Year-end share price, {0} to {1}, and the current price", monthLong(ys[0].month), monthLong(ys[ys.length - 1].month))
      : translate("Current share price");
  };

  return (
    <section id="chart" class="company-card">
      <div class="company-card-head">
        <h2>Price</h2>
        <span class="company-muted" data-no-translate>{caption()}</span>
      </div>
      <svg
        viewBox="0 0 1000 250"
        role="img"
        aria-label={description()}
        style={{ display: "block", width: "100%", height: "auto", "font-family": "Inter, sans-serif" }}
        data-no-translate
      >
        <For each={axis().ticks}>
          {(t) => (
            <>
              <path d={`M60 ${at(y(t))}H960`} stroke="#1c1e22" />
              <text class="price-axis" x="50" y={at(y(t) + 4)} text-anchor="end" fill="#9096a1" font-size="11">
                {numberText(t)}
              </text>
            </>
          )}
        </For>
        <Show when={points().length}>
          <path class="price-series" d={`M${series()}`} fill="none" stroke="#7aa7ff" stroke-width="2" />
        </Show>
        <For each={points()}>
          {(p, i) => (
            <>
              <circle cx={at(x(i()))} cy={at(y(p.value))} r="3" fill="#7aa7ff" />
              <text
                class="price-value"
                x={at(x(i()))}
                y={at(y(p.value) - 9)}
                text-anchor="middle"
                fill="#d1d4dc"
                font-size="11"
                stroke="#131416"
                stroke-width="3"
                paint-order="stroke"
              >
                {cellText(p.value, "money")}
              </text>
              <text class="price-x" x={at(x(i()))} y="236" text-anchor="middle" fill="#9096a1" font-size="11">
                {p.month === null ? translate("Now") : periodHeader(p.month)}
              </text>
            </>
          )}
        </For>
      </svg>
    </section>
  );
}
