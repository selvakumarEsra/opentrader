/*
 * The BL/BR rule (specs/blbr.md REQ-BLBR-001): each bar's signal, its series label (`Bl9`, `Br2`) and the Bull and
 * Bear levels. The plugin kit computes the same rule for the screener's Trend column (plugins/kit/src/blbr.rs); one
 * fixture (__tests__/fixtures/blbr-hindzinc.json) checks both.
 *
 *   Until the first signal, a close above the previous bar's high is a BL signal, below its low a BR one. After it,
 *   a close above Bull is BL, below Bear BR; otherwise the levels stay.
 *   Levels after a signal of the same side as the last one: BL sets Bull to its high and Bear to the last signal
 *   bar's low (BR: Bear to its low, Bull to the last signal bar's high). After the first signal or a change of side:
 *   the bar's high and low.
 *   Numbering: the active side's signal adds one. The other side's is a counter-signal: it continues that side's
 *   count when the previous signal was of that side too, else it is numbered 1; at 2 that side becomes the active
 *   series and the other side's count goes back to 0.
 */

export type BlbrBar = { time: number; open: number; high: number; low: number; close: number; volume?: number };

/** 1 for BL, -1 for BR. */
export type BlbrSide = 1 | -1;

export type BlbrPoint = {
  /** The signal on this bar, if any. */
  signal: { side: BlbrSide; count: number } | null;
  /** The latest signal at this bar, carried forward, and the bars since it (0 on the signal bar). */
  latest: { side: BlbrSide; count: number; barsAgo: number } | null;
  /** The levels after this bar; null before the first signal. */
  bull: number | null;
  bear: number | null;
  /** 100 × (level − close) / close, 2 decimals; 0 when the close is 0. */
  bullPct: number | null;
  bearPct: number | null;
};

const pct = (level: number, close: number) => (close === 0 ? 0 : Math.round((10000 * (level - close)) / close) / 100);

/** The rule over `bars`, oldest first: one point per bar. */
export function blbr(bars: readonly BlbrBar[]): BlbrPoint[] {
  const out: BlbrPoint[] = [];
  let bull: number | null = null;
  let bear: number | null = null;
  let active: BlbrSide | 0 = 0;
  const count = { 1: 0, [-1]: 0 } as Record<BlbrSide, number>;
  let last: { side: BlbrSide; at: number } | null = null;
  let latest: { side: BlbrSide; count: number; at: number } | null = null;
  for (let i = 0; i < bars.length; i++) {
    const b = bars[i];
    let side: BlbrSide | 0 = 0;
    if (i > 0) {
      const up: number = last ? bull! : bars[i - 1].high;
      const down: number = last ? bear! : bars[i - 1].low;
      side = b.close > up ? 1 : b.close < down ? -1 : 0;
    }
    let signal: BlbrPoint["signal"] = null;
    if (side) {
      if (last && last.side === side) {
        const ls = bars[last.at];
        if (side === 1) [bull, bear] = [b.high, ls.low];
        else [bull, bear] = [ls.high, b.low];
      } else [bull, bear] = [b.high, b.low];
      if (!active) {
        active = side;
        count[side] = 1;
      } else if (side === active) count[side] += 1;
      else {
        count[side] = last?.side === side ? count[side] + 1 : 1;
        if (count[side] >= 2) {
          active = side;
          count[-side as BlbrSide] = 0;
        }
      }
      signal = { side, count: count[side] };
      last = { side, at: i };
      latest = { side, count: count[side], at: i };
    }
    out.push({
      signal,
      latest: latest ? { side: latest.side, count: latest.count, barsAgo: i - latest.at } : null,
      bull,
      bear,
      bullPct: bull === null ? null : pct(bull, b.close),
      bearPct: bear === null ? null : pct(bear, b.close),
    });
  }
  return out;
}

/** A signal's label: `Bl9`, `Br2`. */
export const blbrLabel = (s: { side: BlbrSide; count: number }): string => `${s.side === 1 ? "Bl" : "Br"}${s.count}`;

/** The signed count of a label (BL positive, BR negative), the screener's `blbr.signed`. */
export const blbrSigned = (s: { side: BlbrSide; count: number }): number => s.side * s.count;

/** The label of a signed count (`9` → `Bl9`, `-2` → `Br2`); null for none or 0. */
export function labelOfSigned(v: number | null | undefined): string | null {
  if (v === null || v === undefined || !Number.isFinite(v) || v === 0) return null;
  return blbrLabel({ side: v > 0 ? 1 : -1, count: Math.abs(Math.round(v)) });
}

/** The random bars of the kit/window cross-check (REQ-BLBR-001.A5): a walk of whole cents from an LCG, the same in
 *  plugins/kit/src/blbr.rs, so both sides compute on identical numbers. */
export function randomBars(seed: number, n: number): BlbrBar[] {
  let s = seed >>> 0;
  const next = () => (s = (Math.imul(s, 1664525) + 1013904223) >>> 0);
  const out: BlbrBar[] = [];
  let close = 10000;
  for (let i = 0; i < n; i++) {
    const open = close;
    close = Math.max(100, close + ((next() >>> 8) % 201) - 100);
    const high = Math.max(open, close) + ((next() >>> 8) % 50);
    const low = Math.max(1, Math.min(open, close) - ((next() >>> 8) % 50));
    out.push({ time: 86400 * i, open: open / 100, high: high / 100, low: low / 100, close: close / 100, volume: 1000 });
  }
  return out;
}

/** A summary of the rule over bars, compared between the kit and the window: labels, levels and ages folded into a
 *  few numbers. */
export function blbrDigest(points: readonly BlbrPoint[]): { signals: number; signedSum: number; weighted: number; agesSum: number; bullSum: number; bearSum: number } {
  let signals = 0;
  let signedSum = 0;
  let weighted = 0;
  let agesSum = 0;
  let bullSum = 0;
  let bearSum = 0;
  points.forEach((p, i) => {
    if (p.signal) {
      signals += 1;
      signedSum += blbrSigned(p.signal);
      weighted += (i + 1) * blbrSigned(p.signal);
    }
    if (p.latest) agesSum += p.latest.barsAgo;
    bullSum += p.bull ?? 0;
    bearSum += p.bear ?? 0;
  });
  return { signals, signedSum, weighted, agesSum, bullSum: Math.round(bullSum * 100) / 100, bearSum: Math.round(bearSum * 100) / 100 };
}
