/*
 * The company page (specs/fundamentals-view.md): an Indian company's fundamentals from the owner's market data hub,
 * shown in a tab of its own when a stock's name is clicked in the Screener's India market (REQ-FUND-VIEW-003). The
 * tab closes like any tab (REQ-FUND-VIEW-013); "Open chart" shows the company in the chart tab it came from.
 *
 * Layout from the Claude Design artboard "Company fundamentals": header, section tabs, Summary tiles, the price
 * chart, then the Quarters, Profit & Loss, Balance Sheet, Cash Flow and Ratios tables. Every figure is computed from
 * the hub's raw values by src/data/company-fundamentals.ts.
 */
import { createEffect, createMemo, createResource, createSignal, For, Match, on, Show, Switch, type JSX } from "solid-js";
import type { HubFailure, HubFundamentals } from "../../bindings";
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
import { companyHeaderName, croreText, dayText, DASH, failureNote, periodLabel, rupeeText, type OpenCompany } from "../../data/company-page";
import { saveFile } from "../../data/save-file";
import { watchlistStore } from "../../data/watchlist-store";
import { numberText } from "../../i18n/format";
import { translate, translateWith } from "../../i18n/translator";
import { settings } from "../header/app-settings/store";
import { setAppSettingsTab } from "../shell/app-dialogs";
import { companyFundamentals } from "../../data/hub/fundamentals";
import { sessionAccount, signIn } from "./sign-in";
import { ExchangeBadges } from "./ExchangeBadges";
import { PriceHistoryChart } from "./PriceHistoryChart";
import { StatementTable } from "./StatementTable";

type Loaded = { ok: true; data: HubFundamentals } | { ok: false; failure: HubFailure };

/** Read through the hub sign-in (REQ-FUND-VIEW-014); again when the address or the signed-in account changes. */
async function load(key: { listing: string; address: string; account: string }): Promise<Loaded> {
  const r = await companyFundamentals(key.listing);
  return r.ok ? { ok: true, data: r.data } : { ok: false, failure: r.failure };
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
  const [res] = createResource(() => ({ listing: props.company.listing, address: settings.hubAddress, account: sessionAccount() }), load);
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
  const name = () => companyHeaderName(view()?.company?.company_name, props.company);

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

  // Header buttons (REQ-FUND-VIEW-008).
  const inWatchlist = () => {
    const id = watchlistStore.activeId();
    return !!id && watchlistStore.listHas(id, props.company.listing);
  };
  const addToWatchlist = () => {
    watchlistStore.addSymbols([{ ticker: props.company.listing, short: code, last: "—", changePercent: "0.00%", prePostChange: "0.00%", flag: null }], null);
  };
  const openChart = () => props.onOpenChart(props.company.listing);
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
    <div class="ot-company" data-name="company-page">
      <div class="ot-company-bar">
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
                {/* Every section says it is loading (REQ-FUND-VIEW-003.A5), the figures here too. */}
                <Show when={view()} fallback={<div class="ot-company-loading ot-company-summary-loading">{translate("Loading…")}</div>}>
                <Tile label={translate("Market Cap")} value={croreText(view()?.summary.marketCap ?? null)} />
                <Tile label={translate("Current Price")} value={rupeeText(view()?.summary.currentPrice ?? null)} />
                <Tile label={translate("Face Value")} value={rupeeText(view()?.summary.faceValue ?? null)} />
                <Tile label={translate("Stock P/E")} value={view()?.summary.pe != null ? numberText(view()!.summary.pe!, { minimumFractionDigits: 1, maximumFractionDigits: 1 }) : DASH} />
                <Tile label={translate("Net Profit (TTM)")} value={croreText(view()?.summary.ttmNetProfit ?? null)} />
                <Tile label={translateWith("Net Worth ({0})", yearLabel())} value={croreText(view()?.summary.netWorth ?? null)} />
                <Tile label={translateWith("Borrowings ({0})", yearLabel())} value={croreText(view()?.summary.borrowings ?? null)} />
                <Tile label={translateWith("Cash & Bank ({0})", yearLabel())} value={croreText(view()?.summary.cashAndBank ?? null)} />
                </Show>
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
  const note = () => failureNote(props.failure);
  return (
    <section class="ot-company-card ot-company-note" data-name={`company-failure-${props.failure.code}`}>
      <p>{translate(note().text)}</p>
      <Show when={note().reference}>{(d) => <p class="ot-company-muted" data-no-translate>{d()}</p>}</Show>
      <Show when={note().signIn}>
        <button type="button" class="ot-company-btn is-primary" data-name="company-sign-in" onClick={signIn}>
          {translate("Sign in")}
        </button>
      </Show>
      <Show when={note().settings}>
        {(kind) => (
          <button
            type="button"
            class="ot-company-btn"
            classList={{ "is-primary": kind() === "primary" }}
            data-name="company-open-settings"
            onClick={() => setAppSettingsTab("hub")}
          >
            {translate("Open Settings")}
          </button>
        )}
      </Show>
    </section>
  );
}
