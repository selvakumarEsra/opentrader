/*
 * The Company page (specs/fundamentals-view.md REQ-FUND-001, design specs/fundamentals-view.design.md): full width in
 * place of the charts, a top bar (← Chart, "Company", the ticker, "From your database") over the content column.
 * The content is keyed by the stock, so nothing of the previous company is left when the chart's symbol changes.
 */
import { Match, Show, Switch, type JSX } from "solid-js";
import type { CompanyState } from "../../data/company-store";
import { CompanyDataNotice } from "./CompanyDataNotice";
import { CompanyHeader } from "./CompanyHeader";
import { openingBasis } from "./derive";
import { SectionNav } from "./SectionNav";
import { PriceCard } from "./PriceCard";
import { StatementSections } from "./StatementSections";
import { SummaryCard } from "./SummaryCard";

function Status(props: { text: string }) {
  return (
    <div class="company-data-notice" role="status">
      <p class="company-data-notice-message">{props.text}</p>
    </div>
  );
}

export function CompanyPage(props: { symbol: string | null; load: CompanyState; onBack: () => void }): JSX.Element {
  return (
    <div class="company-page" data-name="company-page">
      <div class="company-topbar">
        <button type="button" class="company-back" onClick={() => props.onBack()}>
          ← Chart
        </button>
        <span class="company-label">Company</span>
        <span class="company-ticker" data-no-translate>{props.symbol}</span>
        <span class="company-badge">From your database</span>
      </div>
      <Show when={props.symbol} keyed>
        <div class="company-content">
          <Switch>
            <Match when={props.load.status === "loading"}>
              <Status text="Loading…" />
            </Match>
            <Match when={props.load.status === "unsupported"}>
              <Status text="Company pages are available for Indian stocks only." />
            </Match>
            <Match when={props.load.status === "error" && props.load}>
              {(l) => <CompanyDataNotice error={l().error} />}
            </Match>
            <Match when={props.load.status === "ok" && props.load}>
              {(l) => (
                <>
                  <CompanyHeader data={l().data} symbol={props.symbol ?? ""} />
                  <SectionNav />
                  <SummaryCard data={l().data} basis={openingBasis(l().data)} />
                  <PriceCard data={l().data} />
                  <StatementSections data={l().data} />
                </>
              )}
            </Match>
          </Switch>
        </div>
      </Show>
    </div>
  );
}
