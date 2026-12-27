/*
 * "Download results as CSV" of the stock and ETF screeners: every row of the screen shown (its own scan), in the
 * reference CSV format (./screener-csv), on the screen's plugin market when it has one. A scan refused (the web version's server bounds its size) or failed is told.
 */
import { showConfirm } from "../../components/Dialogs";
import { saveFile } from "../../data/save-file";
import { screenerFields, screenerScan } from "../../data/screener-api";
import { planScreen } from "../../data/screener-query";
import { screenerStore } from "../../data/screener-store";
import { trackScreener } from "../../data/screener-telemetry";
import { formatted, translate } from "../../i18n/translator";
import { watchlistTickers } from "./FilterPills";
import { activeMarket } from "./plugin-markets";
import { MAX_ROWS, csvFileName, screenCsv } from "./screener-csv";

/** Why an export did not come: what to do about too many columns, else the error as it is. */
function failureText(e: unknown): string {
  const error = e instanceof Error ? e.message : String(e);
  if (/^too many columns/.test(error)) return translate("This screen has too many columns for so many rows. Remove some columns or add a filter, then download it again.");
  return formatted(error);
}

export async function downloadScreenCsv(): Promise<void> {
  const s = screenerStore.screen();
  trackScreener("screener_exported", { screener: s.type ?? "stock", to: "csv" });
  try {
    const market = activeMarket(s);
    const known = new Set((await screenerFields(market)).filter((f) => f.available).map((f) => f.id));
    // As the table: a plugin market's filter on a field its rows do not hold matches nothing (REQ-SCREEN-MKT-002.A6).
    const plan = planScreen({ ...s, market: market ?? undefined }, (f) => known.has(f), watchlistTickers(s.watchlistId), market ? (f) => known.has(f) : undefined);
    const res = await screenerScan({ columns: plan.fields, filter: plan.filter, sort: plan.sort, range: [0, MAX_ROWS], tickers: plan.tickers }, market);
    await saveFile(csvFileName(s.title), screenCsv(res.rows, plan.columns, plan.fields));
  } catch (e) {
    console.warn("[screener] export", e);
    showConfirm({ title: "Export failed", text: failureText(e), mainText: "Ok", cancelText: null, intent: "neutral", onConfirm: () => {} });
  }
}
