/*
 * The company page (specs/fundamentals-view.md): an Indian company's fundamentals from the owner's market data hub,
 * shown in the chart canvas's place when a stock's name is clicked in the Screener's India market. The chart stays
 * alive underneath; "← Chart" and Esc bring it back unchanged.
 *
 * Layout from the Claude Design artboard "Company fundamentals": header, section tabs, Summary tiles, the price
 * chart, then the Quarters, Profit & Loss, Balance Sheet, Cash Flow and Ratios tables. Every figure is computed from
 * the hub's raw values by src/data/company-fundamentals.ts.
 */
import { createEffect, createMemo, createResource, createSignal, For, Match, on, onMount, Show, Switch, type JSX } from "solid-js";
import { commands, type HubFailure, type HubFundamentals } from "../../bindings";
import {
  annualResults,
  balanceSheet,
  cashFlow,
  companyOf,
  defaultBasis,
  priceHistory,
  quarterlyResults,
  ratios,
  statementsOf,
  storedBases,
  summaryFigures,
  type Basis,
  type Table,
} from "../../data/company-fundamentals";
import { companyWorkbook, summarySheet, tableSheet, XLSX_TYPE } from "../../data/company-export";
import { closeCompanyPage, croreText, dayText, DASH, periodLabel, rupeeText, type OpenCompany } from "../../data/company-page";
import { saveFile } from "../../data/save-file";
import { watchlistStore } from "../../data/watchlist-store";
import { numberText } from "../../i18n/format";
import { translate, translateWith } from "../../i18n/translator";
import { settings } from "../header/app-settings/store";
import { setAppSettingsTab } from "../shell/app-dialogs";
import { ExchangeBadges } from "./ExchangeBadges";
import { PriceHistoryChart } from "./PriceHistoryChart";
import { StatementTable } from "./StatementTable";

type Loaded = { ok: true; data: HubFundamentals } | { ok: false; failure: HubFailure };

async function load(key: { listing: string; address: string }): Promise<Loaded> {
  const r = await commands.hubCompanyFundamentals(key.address, key.listing);
  return r.status === "ok" ? { ok: true, data: r.data as HubFundamentals } : { ok: false, failure: r.error };
}

const SECTIONS = [
  { id: "summary", label: "Summary" },
  { id: "chart", label: "Chart" },
  { id: "quarters", label: "Quarters" },
  { id: "pl", label: "Profit & Loss" },
  { id: "bs", label: "Balance Sheet" },
  { id: "cf", label: "Cash Flow" },
  { id: "ratios", label: "Ratios" },
] as const;

export function CompanyPage(props: { company: OpenCompany; onOpenChart: (listing: string) => void }) {
  const [res] = createResource(() => ({ listing: props.company.listing, address: settings.hubAddress }), load);
  const data = () => {
    const r = res();
    return r?.ok ? r.data : null;
  };
  const failure = () => {
    const r = res();
    return r && !r.ok ? r.failure : null;
  };

  // The basis resets with each company (REQ-FUND-VIEW-009).
  const [basis, setBasis] = createSignal<Basis>("consolidated");
  createEffect(on(data, (d) => d && setBasis(defaultBasis(d))));
  const bases = createMemo(() => (data() ? storedBases(data()!) : []));

  const view = createMemo(() => {
    const d = data();
    if (!d) return null;
    const s = statementsOf(d, basis());
    const company = companyOf(d, basis());
    return {
      company,
      summary: summaryFigures(company, s),
      quarters: quarterlyResults(s),
      pl: annualResults(s),
      bs: balanceSheet(s),
      cf: cashFlow(s),
      ratios: ratios(s),
      prices: priceHistory(s),
    };
  });

  const [exchange, code] = props.company.listing.includes(":") ? props.company.listing.split(":") : ["", props.company.listing];
  const name = () => view()?.company?.company_name ?? props.company.name;

  // Section tabs: scroll to a section; the section in view is highlighted (REQ-FUND-VIEW-004.A4).
  let scroller!: HTMLDivElement;
  const [current, setCurrent] = createSignal<string>("summary");
  const goTo = (id: string) => {
    const el = scroller.querySelector<HTMLElement>(`[data-section="${id}"]`);
    if (el) scroller.scrollTo({ top: el.offsetTop - stickyHeight(), behavior: "smooth" });
  };
  let nav!: HTMLElement;
  const stickyHeight = () => nav?.offsetHeight ?? 0;
  const onScroll = () => {
    const top = scroller.scrollTop + stickyHeight() + 8;
    let at: string = SECTIONS[0].id;
    for (const s of SECTIONS) {
      const el = scroller.querySelector<HTMLElement>(`[data-section="${s.id}"]`);
      if (el && el.offsetTop <= top) at = s.id;
    }
    // At the bottom, the last section is the one being read even when it is short.
    if (scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 2) at = SECTIONS[SECTIONS.length - 1].id;
    setCurrent(at);
  };

  // Esc closes the page when focus is in it (REQ-FUND-VIEW-003.A3).
  let root!: HTMLDivElement;
  onMount(() => root.focus());
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.stopPropagation();
      closeCompanyPage();
    }
  };

  // Header buttons (REQ-FUND-VIEW-008).
  const inWatchlist = () => {
    const id = watchlistStore.activeId();
    return !!id && watchlistStore.listHas(id, props.company.listing);
  };
  const addToWatchlist = () => {
    watchlistStore.addSymbols([{ ticker: props.company.listing, short: code, last: "—", changePercent: "0.00%", prePostChange: "0.00%", flag: null }], null);
  };
  const openChart = () => {
    closeCompanyPage();
    props.onOpenChart(props.company.listing);
  };
  const exportExcel = () => {
    const v = view();
    if (!v) return;
    const sheets = [
      summarySheet(translate("Summary"), name(), props.company.listing, v.summary, periodLabel),
      tableSheet(translate("Quarters"), translatedRows(v.quarters), periodLabel),
      tableSheet(translate("Profit & Loss"), translatedRows(v.pl), periodLabel),
      tableSheet(translate("Balance Sheet"), translatedRows(v.bs), periodLabel),
      tableSheet(translate("Cash Flow"), translatedRows(v.cf), periodLabel),
      tableSheet(translate("Ratios"), translatedRows(v.ratios), periodLabel),
    ];
    void saveFile(`${code} fundamentals.xlsx`, companyWorkbook(sheets), XLSX_TYPE);
  };

  const yearLabel = () => {
    const y = view()?.summary.balanceYear;
    return y ? periodLabel(y) : DASH;
  };

  /** "Consolidated Figures in Rs. Crores / View Standalone" (REQ-FUND-VIEW-009). */
  const basisCaption = (): JSX.Element => {
    const other: Basis = basis() === "consolidated" ? "standalone" : "consolidated";
    return (
      <span class="ot-company-caption">
        {basis() === "consolidated" ? translate("Consolidated Figures in Rs. Crores") : translate("Standalone Figures in Rs. Crores")}
        <Show when={bases().includes(other)}>
          {" / "}
          <button type="button" class="ot-company-link" data-name="company-basis" onClick={() => setBasis(other)}>
            {other === "standalone" ? translate("View Standalone") : translate("View Consolidated")}
          </button>
        </Show>
      </span>
    );
  };

  const section = (id: string, title: string, caption: () => JSX.Element, table: () => Table | undefined, money = true) => (
    <section class="ot-company-card" data-section={id}>
      <div class="ot-company-card-head">
        <h2>{title}</h2>
        {caption()}
      </div>
      <Show when={table()} fallback={<div class="ot-company-loading">{translate("Loading…")}</div>}>
        {(t) => <StatementTable table={t()} corner={money ? "₹ crore" : ""} />}
      </Show>
    </section>
  );

  // Scroll back to the top for another company.
  createEffect(on(() => props.company.listing, () => scroller && (scroller.scrollTop = 0), { defer: true }));

  return (
    <div class="ot-company" ref={root} tabindex="-1" onKeyDown={onKey} data-name="company-page">
      <div class="ot-company-bar">
        <button type="button" class="ot-company-back ot-company-link" data-name="company-back" onClick={closeCompanyPage}>
          <span class="ot-flip-rtl">←</span> {translate("Chart")}
        </button>
        <span class="ot-company-muted">{translate("Company")}</span>
        <span class="ot-company-strong" data-no-translate>{props.company.listing}</span>
        <span class="ot-company-badge">{translate("From your database")}</span>
      </div>
      <div class="ot-company-scroll" ref={scroller} onScroll={onScroll}>
        <div class="ot-company-body">
          <div class="ot-company-head">
            <div class="ot-company-title">
              <h1 data-no-translate>{name()}</h1>
              <div class="ot-company-price-line">
                <span class="ot-company-price ot-value" data-no-translate>{rupeeText(view()?.summary.currentPrice ?? null)}</span>
                <span class="ot-company-muted" data-no-translate>
                  {exchange ? `${exchange}: ${code}` : code}
                  {view()?.summary.faceValue != null ? ` · ${translateWith("Face value {0}", rupeeText(view()!.summary.faceValue))}` : ""}
                </span>
                <span class="ot-exchange-badges" data-name="company-exchanges">
                  <ExchangeBadges exchanges={data()?.exchanges} />
                </span>
                <Show when={data()}>
                  {(d) => <span class="ot-company-muted">{translateWith("Data as of {0}", dayText(d().as_of))}</span>}
                </Show>
              </div>
            </div>
            <div class="ot-company-actions">
              <button type="button" class="ot-company-btn" data-name="company-watchlist" disabled={inWatchlist()} onClick={addToWatchlist}>
                {inWatchlist() ? translate("In watchlist") : translate("Add to watchlist")}
              </button>
              <button type="button" class="ot-company-btn" data-name="company-export" disabled={!view()} onClick={exportExcel}>
                {translate("Export to Excel")}
              </button>
              <button type="button" class="ot-company-btn is-primary" data-name="company-open-chart" onClick={openChart}>
                {translate("Open chart")}
              </button>
            </div>
          </div>

          <nav class="ot-company-tabs" ref={nav} aria-label={translate("Sections")}>
            <For each={SECTIONS}>
              {(s) => (
                <button type="button" class="ot-company-tab" classList={{ "is-current": current() === s.id }} onClick={() => goTo(s.id)}>
                  {translate(s.label)}
                </button>
              )}
            </For>
          </nav>

          <Switch>
            <Match when={failure()}>{(f) => <FailureNote failure={f()} />}</Match>
            <Match when={res.loading || view()}>
              <section class="ot-company-card ot-company-summary" data-section="summary">
                <Tile label={translate("Market Cap")} value={croreText(view()?.summary.marketCap ?? null)} />
                <Tile label={translate("Current Price")} value={rupeeText(view()?.summary.currentPrice ?? null)} />
                <Tile label={translate("Face Value")} value={rupeeText(view()?.summary.faceValue ?? null)} />
                <Tile label={translate("Stock P/E")} value={view()?.summary.pe != null ? numberText(view()!.summary.pe!, { minimumFractionDigits: 1, maximumFractionDigits: 1 }) : DASH} />
                <Tile label={translate("Net Profit (TTM)")} value={croreText(view()?.summary.ttmNetProfit ?? null)} />
                <Tile label={translateWith("Net Worth ({0})", yearLabel())} value={croreText(view()?.summary.netWorth ?? null)} />
                <Tile label={translateWith("Borrowings ({0})", yearLabel())} value={croreText(view()?.summary.borrowings ?? null)} />
                <Tile label={translateWith("Cash & Bank ({0})", yearLabel())} value={croreText(view()?.summary.cashAndBank ?? null)} />
              </section>

              <section class="ot-company-card" data-section="chart">
                <Show when={view()} fallback={<div class="ot-company-loading">{translate("Loading…")}</div>}>
                  {(v) => <PriceHistoryChart prices={v().prices} now={v().summary.currentPrice} />}
                </Show>
              </section>

              {section("quarters", translate("Quarterly Results"), () => <span class="ot-company-caption">{translate("Figures in ₹ crore")}</span>, () => view()?.quarters)}
              {section("pl", translate("Profit & Loss"), basisCaption, () => view()?.pl)}
              {section("bs", translate("Balance Sheet"), basisCaption, () => view()?.bs)}
              {section("cf", translate("Cash Flows"), basisCaption, () => view()?.cf)}
              {section("ratios", translate("Ratios"), basisCaption, () => view()?.ratios, false)}
            </Match>
          </Switch>
        </div>
      </div>
    </div>
  );
}

/** The rows' labels in the interface language, for the exported sheets. */
function translatedRows(t: Table): Table {
  return { ...t, rows: t.rows.map((r) => ({ ...r, label: translate(r.label) })) };
}

function Tile(props: { label: string; value: string }) {
  return (
    <div class="ot-company-tile">
      <span class="ot-company-muted">{props.label}</span>
      <span class="ot-company-tile-value ot-value" data-no-translate>{props.value}</span>
    </div>
  );
}

/** Each outcome of REQ-FUND-VIEW-002 in its own words (REQ-FUND-VIEW-003.A4). */
function FailureNote(props: { failure: HubFailure }) {
  return (
    <section class="ot-company-card ot-company-note" data-name={`company-failure-${props.failure.code}`}>
      <Switch fallback={
        <>
          <p>{translate("The market data hub could not give this company's fundamentals.")}</p>
          <Show when={props.failure.detail}>{(d) => <p class="ot-company-muted" data-no-translate>{d()}</p>}</Show>
        </>
      }>
        <Match when={props.failure.code === "not_configured"}>
          <p>{translate("Company fundamentals come from your market data hub. Set its address and token in Settings.")}</p>
          <button type="button" class="ot-company-btn is-primary" data-name="company-open-settings" onClick={() => setAppSettingsTab("hub")}>
            {translate("Open Settings")}
          </button>
        </Match>
        <Match when={props.failure.code === "token_rejected"}>
          <p>{translate("The market data hub refused the token. Replace it in Settings.")}</p>
          <button type="button" class="ot-company-btn" onClick={() => setAppSettingsTab("hub")}>{translate("Open Settings")}</button>
        </Match>
        <Match when={props.failure.code === "no_data"}>
          <p>{translate("No fundamentals stored for this company yet.")}</p>
        </Match>
        <Match when={props.failure.code === "market_not_enabled"}>
          <p>{translate("Company fundamentals are for Indian companies only.")}</p>
        </Match>
      </Switch>
    </section>
  );
}
