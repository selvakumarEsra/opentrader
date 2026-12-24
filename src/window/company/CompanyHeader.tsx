/*
 * The Company page's header (specs/fundamentals-view.md REQ-FUND-003, design specs/fundamentals-view.design.md): the
 * company name, the current price with the exchange and face value beside it, and the three actions. The actions are
 * drawn here; what they do is REQ-FUND-006.
 */
import { translateWith } from "../../i18n/translator";
import { companyRow, openingBasis, summaryText, summaryValues } from "./derive";
import type { CompanyFundamentals } from "./types";
import "./company-page.css";

/** "BSE: 506906 · Face value ₹ 10.00" for the chart's symbol "BSE:506906". */
function listingText(symbol: string, faceValue: string): string {
  const at = symbol.indexOf(":");
  return translateWith("{0}: {1} · Face value {2}", symbol.slice(0, at), symbol.slice(at + 1), faceValue);
}

export function CompanyHeader(props: { data: CompanyFundamentals; symbol: string }) {
  const basis = () => openingBasis(props.data);
  const values = () => summaryValues(props.data, basis());
  return (
    <div class="company-header">
      <div class="company-header-main">
        <h1 class="company-name" data-no-translate>{companyRow(props.data, basis())?.company_name ?? ""}</h1>
        <div class="company-quote">
          <span class="company-price" data-no-translate>{summaryText(values().price, "rupees")}</span>
          <span class="company-listing" data-no-translate>
            {listingText(props.symbol, summaryText(values().faceValue, "rupees"))}
          </span>
        </div>
      </div>
      <div class="company-actions">
        <button type="button" class="company-action">Add to watchlist</button>
        <button type="button" class="company-action">Export to Excel</button>
        <button type="button" class="company-action company-action-primary">Open chart</button>
      </div>
    </div>
  );
}
