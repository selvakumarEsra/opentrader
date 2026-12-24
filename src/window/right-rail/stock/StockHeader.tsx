/*
 * The Stock panel's header (REQ-STOCK-002): code, name, price, change, the quote's time, and the grid of quote and
 * valuation values; collapsed it shows the first three rows. Then the extended-hours and futures lines (REQ-STOCK-003).
 */
import { translateWith } from "../../../i18n/translator";
import { For, Show, createSignal } from "solid-js";
import * as kv from "../../../data/kv";
import { emitAppEvent } from "../../../data/app-events";
import { DASH, against, compact, fixed, percent, priceDigits, toneClass, type QuoteDetail } from "../../../data/stock-detail";

const OPEN_KEY = "ot:stock:headerOpen";
/** Rows shown collapsed. */
export const COLLAPSED_ROWS = 3;

/** The exchange's time zone of a symbol. */
export function zoneOf(symbol: string): { tz: string; label: string } {
  const ex = symbol.split(":")[0];
  if (ex === "HK") return { tz: "Asia/Hong_Kong", label: "HKT" };
  if (ex === "SH" || ex === "SZ") return { tz: "Asia/Shanghai", label: "CST" };
  return { tz: "America/New_York", label: "ET" };
}

export function timeText(sec: number | null | undefined, symbol: string, withDate = true): string {
  if (sec == null || !Number.isFinite(sec)) return "";
  const z = zoneOf(symbol);
  const opts: Intl.DateTimeFormatOptions = withDate
    ? { timeZone: z.tz, month: "short", day: "numeric", hour: "2-digit", minute: "2-digit", second: "2-digit", hourCycle: "h23" }
    : { timeZone: z.tz, hour: "2-digit", minute: "2-digit", hourCycle: "h23" };
  return `${new Intl.DateTimeFormat("en-US", opts).format(new Date(sec * 1000)).replace(",", "")} ${z.label}`;
}

type Cell = { label: string; value: (d: QuoteDetail) => string; tone?: (d: QuoteDetail) => -1 | 0 | 1; hint?: string };

/** The grid, row by row, three columns (moomoo's order). */
export function rows(): (Cell | null)[][] {
  const px = (k: keyof QuoteDetail) => (d: QuoteDetail) => fixed(d[k] as number | null, priceDigits(d.price));
  const vs = (k: keyof QuoteDetail) => (d: QuoteDetail) => against(d[k] as number | null, d.prevClose);
  return [
    [
      { label: "High", value: px("high"), tone: vs("high") },
      { label: "Open", value: px("open"), tone: vs("open") },
      { label: "Mkt Cap", value: (d) => compact(d.marketCap) },
    ],
    [
      { label: "Low", value: px("low"), tone: vs("low") },
      { label: "Prev Close", value: px("prevClose") },
      { label: "Float Mkt Cap", value: (d) => compact(d.floatMarketCap) },
    ],
    [
      { label: "Volume", value: (d) => compact(d.volume) },
      { label: "P/E TTM", value: (d) => fixed(d.peTtm) },
      { label: "Total Shares", value: (d) => compact(d.shares) },
    ],
    [
      { label: "Turnover", value: (d) => compact(d.turnover) },
      { label: "P/E LFY", value: (d) => fixed(d.peLfy) },
      { label: "Free Float", value: (d) => compact(d.floatShares) },
    ],
    [
      { label: "52wk High", value: px("high52w"), tone: vs("high52w") },
      { label: "P/E FWD", value: (d) => fixed(d.peForward) },
      { label: "Vol Ratio", value: (d) => fixed(d.volumeRatio) },
    ],
    [
      { label: "52wk Low", value: px("low52w"), tone: vs("low52w") },
      { label: "P/B", value: (d) => fixed(d.pb, 3) },
      { label: "Turnover %", value: (d) => percent(d.turnoverRate) },
    ],
    [
      { label: "Highest", value: px("highest"), tone: vs("highest") },
      { label: "Dividend TTM", value: (d) => fixed(d.dividendTtm, 3) },
      { label: "Range %", value: (d) => percent(d.rangePercent) },
    ],
    [
      { label: "Lowest", value: px("lowest"), tone: vs("lowest") },
      { label: "Div Yield TTM", value: (d) => (d.dividendYieldTtm == null ? DASH : `${fixed(d.dividendYieldTtm, 3)}%`) },
      { label: "Avg Price", value: px("avgPrice"), tone: vs("avgPrice") },
    ],
    [
      { label: "Bid/Ask %", value: (d) => percent(d.bidAskRatio), hint: "(Bid volume − ask volume) ÷ (bid volume + ask volume) of the order book" },
      { label: "IV Rank", value: (d) => fixed(d.ivRank, 0) },
      { label: "Beta", value: (d) => fixed(d.beta, 3) },
    ],
    [
      { label: "Lot Size", value: (d) => (d.lotSize != null ? String(d.lotSize) : DASH) },
      { label: "IV", value: (d) => percent(d.iv) },
      null,
    ],
  ];
}

type Props = { symbol: string; name: string; detail: QuoteDetail | null; error: string | null; plugin: string };

export function StockHeader(props: Props) {
  const [open, setOpen] = createSignal(kv.getItem(OPEN_KEY) === "1");
  const toggle = () => {
    setOpen((o) => !o);
    kv.setItem(OPEN_KEY, open() ? "1" : "0");
  };
  const d = () => props.detail;
  const code = () => props.symbol.split(":").slice(1).join(":") || props.symbol;
  const change = () => (d()?.price != null && d()?.prevClose != null ? d()!.price! - d()!.prevClose! : null);
  const changePct = () => (change() != null && d()!.prevClose ? (change()! / d()!.prevClose!) * 100 : null);
  const tone = () => toneClass(against(d()?.price, d()?.prevClose));
  const shownRows = () => (open() ? rows() : rows().slice(0, COLLAPSED_ROWS));

  return (
    <div class="stock-header">
      <div class="stock-title">
        <span class="stock-code" data-no-translate>{code()}</span>
        <span class="stock-name" data-no-translate>{props.name}</span>
        <button type="button" class="stock-company" data-name="stock-company" onClick={() => emitAppEvent("open-company")}>
          Company
        </button>
      </div>
      <Show
        when={d()}
        fallback={
          <div class="stock-note">
            {props.error === "unsupported" ? "This symbol's data plugin gives no quote details." : props.error ?? "Loading…"}
          </div>
        }
      >
        {(q) => (
          <>
            <div class={`stock-price-row ${tone()}`}>
              <span class="stock-price">{fixed(q().price, priceDigits(q().price))}</span>
              <span class="stock-arrow" aria-hidden="true">{change() == null || change() === 0 ? "" : change()! > 0 ? "↑" : "↓"}</span>
              <span class="stock-change">{fixed(change(), priceDigits(q().price), true)}</span>
              <span class="stock-change">{percent(changePct(), true)}</span>
            </div>
            <div class="stock-asof">{q().time != null ? translateWith("As of {0}", timeText(q().time, props.symbol)) : ""}</div>
            <div class="stock-grid" role="table">
              <For each={shownRows()}>
                {(row) => (
                  <div class="stock-grid-row" role="row">
                    <For each={row}>
                      {(cell) => (
                        <div class="stock-cell" role="cell" title={cell?.hint}>
                          <Show when={cell}>
                            {(c) => (
                              <>
                                <span class="stock-cell-label">{c().label}</span>
                                <span class={`stock-cell-value ${c().tone ? toneClass(c().tone!(q())) : ""}`}>{c().value(q())}</span>
                              </>
                            )}
                          </Show>
                        </div>
                      )}
                    </For>
                  </div>
                )}
              </For>
            </div>
            <button type="button" class="stock-expand" aria-expanded={open()} aria-label={open() ? "Show fewer values" : "Show all values"} onClick={toggle}>
              {open() ? "︿" : "﹀"}
            </button>
            <ExtendedLines symbol={props.symbol} detail={q()} />
          </>
        )}
      </Show>
    </div>
  );
}

const SESSION_LABEL: Record<string, string> = { pre: "Pre Mkt", post: "After Hrs", overnight: "Overnight" };

function ExtendedLines(props: { symbol: string; detail: QuoteDetail }) {
  const e = () => props.detail.extended;
  const f = () => props.detail.futures;
  const digits = () => priceDigits(props.detail.price);
  return (
    <>
      <Show when={e()}>
        {(x) => (
          <div class={`stock-ext ${toneClass(Math.sign(x().change ?? 0) as -1 | 0 | 1)}`} data-testid="stock-extended">
            <span class="stock-ext-label">{SESSION_LABEL[x().session] ?? x().session}</span>
            <span>{fixed(x().price, digits())}</span>
            <span>{fixed(x().change, digits(), true)}</span>
            <span>{percent(x().changePercent, true)}</span>
            <span class="stock-ext-time">{timeText(x().time, props.symbol, false)}</span>
          </div>
        )}
      </Show>
      <Show when={f()}>
        {(x) => (
          <div class={`stock-ext ${toneClass(Math.sign(x().change ?? 0) as -1 | 0 | 1)}`}>
            <span class="stock-ext-label">Futures</span>
            <span>{fixed(x().price, 2)}</span>
            <span>{fixed(x().change, 2, true)}</span>
            <span>{percent(x().changePercent, true)}</span>
            <span class="stock-ext-label">Premium</span>
            <span>{fixed(x().premium, 2)}</span>
          </div>
        )}
      </Show>
    </>
  );
}
