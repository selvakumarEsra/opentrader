/*
 * The Company page (specs/fundamentals-view.md REQ-FUND-001, design specs/fundamentals-view.design.md): full width in
 * place of the charts, a top bar (← Chart, "Company", the ticker, "From your database") over the content column.
 * The content is keyed by the stock, so nothing of the previous company is left when the chart's symbol changes.
 */
import { Match, Show, Switch, type JSX } from "solid-js";
import type { CompanyState } from "../../data/company-store";
import { CompanyDataNotice } from "./CompanyDataNotice";
import { availableBases } from "./derive";
import { PriceCard } from "./PriceCard";
import { StatementSections } from "./StatementSections";
import type { CompanyFundamentals } from "./types";

/** The company row the page names: the one of the basis the tables open on. */
function companyName(data: CompanyFundamentals): string {
  const basis = availableBases(data)[0];
  return (data.companies.find((c) => c.basis === basis) ?? data.companies[0])?.company_name ?? "";
}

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
                  {/* The company header: its name here; the price line and the actions are REQ-FUND-003 / -006. */}
                  <div class="company-header">
                    <h1 class="company-name" data-no-translate>{companyName(l().data)}</h1>
                  </div>
                  {/* Section nav and Summary (REQ-FUND-003) and the Price chart (REQ-FUND-004) mount here. */}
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
