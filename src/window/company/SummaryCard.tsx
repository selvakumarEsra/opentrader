/*
 * The Company page's Summary card (specs/fundamentals-view.md REQ-FUND-003): eight label/value rows in a grid of
 * columns at least 240 px wide. A value whose inputs are missing reads "—", never 0.
 */
import { For } from "solid-js";
import { translate, translateWith } from "../../i18n/translator";
import { summaryText, summaryValues, type SummaryValues } from "./derive";
import type { Basis, CompanyFundamentals } from "./types";
import "./company-page.css";

type SummaryRow = { label: string; value: string };

function summaryRows(v: SummaryValues): SummaryRow[] {
  const p = v.periodLabel;
  return [
    { label: translate("Market Cap"), value: summaryText(v.marketCap, "crore") },
    { label: translate("Current Price"), value: summaryText(v.price, "rupees") },
    { label: translate("Face Value"), value: summaryText(v.faceValue, "rupees") },
    { label: translate("Stock P/E"), value: summaryText(v.pe, "ratio") },
    { label: translate("Net Profit (TTM)"), value: summaryText(v.ttmProfit, "crore") },
    // The balance-sheet labels name the latest year: "Net Worth (Mar 2026)".
    {
      label: p === null ? translate("Net Worth") : translateWith("Net Worth ({0})", p),
      value: summaryText(v.netWorth, "crore"),
    },
    {
      label: p === null ? translate("Borrowings") : translateWith("Borrowings ({0})", p),
      value: summaryText(v.borrowings, "crore"),
    },
    {
      label: p === null ? translate("Cash & Bank") : translateWith("Cash & Bank ({0})", p),
      value: summaryText(v.cash, "crore"),
    },
  ];
}

export function SummaryCard(props: { data: CompanyFundamentals; basis: Basis }) {
  const rows = () => summaryRows(summaryValues(props.data, props.basis));
  return (
    <section id="summary" class="company-summary">
      <For each={rows()}>
        {(r) => (
          <div class="summary-row">
            <span class="summary-label" data-no-translate>{r.label}</span>
            <span class="summary-value" data-no-translate>{r.value}</span>
          </div>
        )}
      </For>
    </section>
  );
}
