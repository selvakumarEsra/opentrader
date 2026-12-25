/*
 * The chart's BL/BR marks while the Blbr screen is open (specs/blbr.md REQ-BLBR-008): each signal bar's label (`Bl`
 * above the bar in the up colour, `Br` below it in the down colour), Bull and Bear as step lines with their price
 * labels on the scale, and the legend's "Blbr" row with the latest label and levels. They are not drawings: nothing
 * here is saved with the layout, listed in the object tree or undone. The rule runs over every loaded bar
 * (src/data/blbr.ts); the marks and lines cover only the bars the chart is given, so they add no time to its scale.
 */
import { createSignal } from "solid-js";
import { LineSeries, LineType, createSeriesMarkers, type IChartApi, type ISeriesApi, type ISeriesMarkersPluginApi, type SeriesMarker, type Time } from "lightweight-charts";
import { blbr, blbrLabel, type BlbrBar, type BlbrSide } from "../../data/blbr";

/** The legend row of a chart: the latest Trend and levels; `label` null when the bars give no signal ("Blbr —"). */
export type BlbrLegend = { label: string | null; side: BlbrSide | null; bull: number | null; bear: number | null };

const [legends, setLegends] = createSignal<ReadonlyMap<number, BlbrLegend>>(new Map());

/** The Blbr legend row of a chart pane, or undefined while it shows none. */
export const blbrLegendOf = (paneId: number): BlbrLegend | undefined => legends().get(paneId);

/** Set (or, null, clear) a pane's legend row. It does not read the map in the caller's scope: an effect that sets
 *  it does not subscribe to it (which would run that effect again for its own write). */
export function setBlbrLegend(paneId: number, l: BlbrLegend | null): void {
  setLegends((cur) => {
    if (!l && !cur.has(paneId)) return cur;
    const next = new Map(cur);
    if (l) next.set(paneId, l);
    else next.delete(paneId);
    return next;
  });
}

type Colors = { up: string; down: string };

/** The marks of one chart. `update` draws them for the bars; `destroy` takes them off. */
export class BlbrOverlay {
  private series: ISeriesApi<any> | null = null;
  private markers: ISeriesMarkersPluginApi<Time> | null = null;
  private bull: ISeriesApi<"Line"> | null = null;
  private bear: ISeriesApi<"Line"> | null = null;

  constructor(readonly chart: IChartApi) {}

  /** Marks for `all` (every loaded bar, oldest first) on `series`, drawn over `shown` (the bars the chart is given).
   *  Returns the legend row. */
  update(series: ISeriesApi<any>, all: readonly BlbrBar[], shown: readonly BlbrBar[], colors: Colors): BlbrLegend {
    this.attach(series, colors);
    const points = blbr(all);
    const first = shown.length ? shown[0].time : Infinity;
    const lastShown = shown.length ? shown[shown.length - 1].time : -Infinity;
    const marks: SeriesMarker<Time>[] = [];
    const bull: { time: Time; value?: number }[] = [];
    const bear: { time: Time; value?: number }[] = [];
    all.forEach((b, i) => {
      if (b.time < first || b.time > lastShown) return;
      const p = points[i];
      const time = b.time as Time;
      if (p.signal) {
        const up = p.signal.side === 1;
        marks.push({ time, position: up ? "aboveBar" : "belowBar", color: up ? colors.up : colors.down, shape: up ? "arrowDown" : "arrowUp", size: 0.5, text: blbrLabel(p.signal) });
      }
      bull.push(p.bull === null ? { time } : { time, value: p.bull });
      bear.push(p.bear === null ? { time } : { time, value: p.bear });
    });
    this.markers?.setMarkers(marks);
    this.bull?.setData(bull);
    this.bear?.setData(bear);
    const last = points[points.length - 1];
    if (!last?.latest) return { label: null, side: null, bull: null, bear: null };
    return { label: blbrLabel(last.latest), side: last.latest.side, bull: last.bull, bear: last.bear };
  }

  /** The marks on `series`: made again when the chart rebuilt it (another chart type). */
  private attach(series: ISeriesApi<any>, colors: Colors): void {
    if (this.series === series) {
      this.bull?.applyOptions({ color: colors.up });
      this.bear?.applyOptions({ color: colors.down });
      return;
    }
    this.destroy();
    this.series = series;
    this.markers = createSeriesMarkers(series, []);
    let pane = 0;
    try {
      pane = series.getPane().paneIndex();
    } catch {
      pane = 0;
    }
    const scale = (series.options() as { priceScaleId?: string }).priceScaleId;
    const line = (title: string, color: string) =>
      this.chart.addSeries(
        LineSeries,
        {
          color,
          lineWidth: 1,
          lineType: LineType.WithSteps,
          title,
          priceScaleId: scale,
          priceLineVisible: false,
          lastValueVisible: true,
          crosshairMarkerVisible: false,
          // The levels follow the price: they do not stretch its scale.
          autoscaleInfoProvider: () => null,
        },
        pane,
      );
    this.bull = line("Bull", colors.up);
    this.bear = line("Bear", colors.down);
  }

  destroy(): void {
    try {
      this.markers?.detach();
    } catch {
      // The series went with its chart.
    }
    for (const s of [this.bull, this.bear]) {
      if (!s) continue;
      try {
        this.chart.removeSeries(s);
      } catch {
        // The chart is already removed.
      }
    }
    this.series = null;
    this.markers = null;
    this.bull = null;
    this.bear = null;
  }
}
