// specs/upstream-sync.md REQ-UPS-017.A2: a script reading `request.dividends` on an Indian stock (NSE:ITC) gets the
// dividends the chart's events hold, each once, placed on the sessions as a US stock's are.
import { describe, expect, it } from "vitest";
import { barmerge, dividends, executeScript, indicator, plot, request, syminfo, type ChartContext } from "oakscriptjs/script";
import { scriptEvents } from "../script-events";
import type { ChartEvent } from "../../../../data/datafeed";

type Exchange = { tz: string; session: string; ticker: string; utcOffsetH: number; openH: number };
const NSE: Exchange = { tz: "Asia/Kolkata", session: "0915-1530", ticker: "NSE:ITC", utcOffsetH: 5.5, openH: 9.25 };
const NYSE: Exchange = { tz: "America/New_York", session: "0930-1600", ticker: "NYSE:KO", utcOffsetH: -5, openH: 9.5 };
const EX_DATES = ["2026-02-04", "2026-05-28"];

/** UNIX s of local `hours` on `day` at the exchange. */
const local = (x: Exchange, day: string, hours: number) => Date.parse(`${day}T00:00Z`) / 1000 + (hours - x.utcOffsetH) * 3600;

/** The session dates (local) on which a script's `request.dividends` reads a dividend, with its amount. */
function dividendSessions(x: Exchange): [string, number][] {
  // The chart's events, stamped at the exchange's local midnight as getEvents does.
  const events: ChartEvent[] = EX_DATES.map((d, i) => ({ time: local(x, d, 0), kind: "dividend", label: "", amount: [6.5, 7.85][i] }));
  const bars = [];
  for (let t = Date.parse("2026-01-01T00:00Z"); t < Date.parse("2026-07-01T00:00Z"); t += 86_400_000) {
    const day = new Date(t).toISOString().slice(0, 10);
    if ([0, 6].includes(new Date(t).getUTCDay())) continue;
    bars.push({ time: local(x, day, x.openH), open: 400, high: 405, low: 398, close: 402, volume: 1e6 });
  }
  const chart: ChartContext = { timeframe: "1D", timezone: x.tz, session: x.session, tickerid: x.ticker, events: (s) => (s === x.ticker ? scriptEvents(events) : {}) };
  const run = executeScript(
    () => {
      indicator("Dividends");
      plot(request.dividends(syminfo.tickerid, dividends.net, { gaps: barmerge.gaps_on }), "Dividend");
    },
    bars,
    {},
    chart,
  );
  const plotted = Object.values(run.result.plots)[0] as Array<{ time: number; value: number | null }>;
  return plotted
    .filter((p) => p.value != null && !Number.isNaN(p.value))
    .map((p) => [new Date((p.time + x.utcOffsetH * 3600) * 1000).toISOString().slice(0, 10), p.value!]);
}

describe("REQ-UPS-017.A2 request.dividends on NSE:ITC", () => {
  it("charts each dividend of the chart's events once, on the same session as a US stock's of the same ex-date", () => {
    const india = dividendSessions(NSE);
    expect(india.map(([, v]) => v)).toEqual([6.5, 7.85]);
    expect(india).toEqual(dividendSessions(NYSE));
    // On the ex-date's session or the next one (the library's lookahead_off), never before the ex-date.
    india.forEach(([day], i) => expect(day >= EX_DATES[i]).toBe(true));
  });
});
