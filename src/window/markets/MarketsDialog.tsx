/*
 * Markets (specs/fundamentals-view.md REQ-FUND-VIEW-011): the main menu's list of markets and, under the chosen
 * one, the companies the owner's market data hub has fundamentals for. Clicking a company's name opens its company
 * page in the chart's place.
 */
import { createMemo, createResource, createSignal, For, Match, onMount, Show, Switch } from "solid-js";
import type { HubFailure, HubListedCompany } from "../../bindings";
import { fundamentalsCompanies } from "../../data/hub/fundamentals";
import { sessionAccount, signIn } from "../company/sign-in";
import { Dialog } from "../../components/Dialog";
import { Icon } from "../../components/Icon";
import { croreText, openCompanyPage } from "../../data/company-page";
import { closeMarkets, filterCompanies, MARKETS } from "../../data/markets";
import { ExchangeBadges } from "../company/ExchangeBadges";
import { translate, translatePlural } from "../../i18n/translator";
import { settings } from "../header/app-settings/store";
import { setAppSettingsTab } from "../shell/app-dialogs";

type Loaded = { ok: true; list: HubListedCompany[] } | { ok: false; failure: HubFailure };

/** Read through the hub sign-in (REQ-FUND-VIEW-014); again when the address or the signed-in account changes. */
async function load(_key: { address: string; account: string }): Promise<Loaded> {
  const r = await fundamentalsCompanies();
  return r.ok ? { ok: true, list: r.data } : { ok: false, failure: r.failure };
}

export function MarketsDialog() {
  const [market, setMarket] = createSignal<string>(MARKETS[0].id);
  const [query, setQuery] = createSignal("");
  const [res] = createResource(() => ({ address: settings.hubAddress, account: sessionAccount() }), load);
  const list = () => {
    const r = res();
    return r?.ok ? r.list : [];
  };
  const failure = () => {
    const r = res();
    return r && !r.ok ? r.failure : null;
  };
  const shown = createMemo(() => filterCompanies(list(), query()));
  let input!: HTMLInputElement;
  onMount(() => input.focus());

  const open = (c: HubListedCompany) => {
    closeMarkets();
    openCompanyPage(c.listing, c.company_name);
  };

  return (
    <Dialog
      look="screen-browser"
      layerClass="layout-browser-backdrop"
      backdrop="close"
      class="scr-open ot-markets"
      data-name="markets-dialog"
      title="Markets"
      onClose={closeMarkets}
      keys={{ target: "document" }}
    >
      <div class="ot-markets-tabs" role="tablist">
        <For each={MARKETS}>
          {(m) => (
            <button type="button" role="tab" class="ot-markets-tab" classList={{ "is-current": market() === m.id }} aria-selected={market() === m.id} onClick={() => setMarket(m.id)}>
              <Icon name={m.flag} size={18} />
              <span>{translate(m.title)}</span>
            </button>
          )}
        </For>
      </div>
      <div class="scr-open-search">
        <span class="scr-open-search-icon"><Icon name="scr-search" size={28} /></span>
        <input
          ref={input}
          class="scr-open-input"
          type="text"
          role="searchbox"
          data-name="markets-search"
          placeholder={translate("Search")}
          value={query()}
          spellcheck={false}
          autocomplete="off"
          onInput={(e) => setQuery(e.currentTarget.value)}
        />
      </div>
      <div class="scr-open-list">
        <Switch>
          <Match when={res.loading}>
            <div class="scr-open-empty">{translate("Loading…")}</div>
          </Match>
          <Match when={failure()}>
            {(f) => (
              <div class="scr-open-empty ot-markets-note" data-name={`markets-failure-${f().code}`}>
                <Switch fallback={<span>{translate("The market data hub could not give the companies.")}</span>}>
                  <Match when={f().code === "not_configured" || f().code === "token_rejected"}>
                    <span>{f().code === "not_configured" ? translate("Company fundamentals come from your market data hub. Set its address and token in Settings.") : translate("The market data hub refused the token. Replace it in Settings.")}</span>
                    <button type="button" class="ot-company-btn is-primary" onClick={() => { closeMarkets(); setAppSettingsTab("hub"); }}>{translate("Open Settings")}</button>
                  </Match>
                  <Match when={f().code === "signed_out"}>
                    <span>{translate("Sign in to your market data hub to see company fundamentals.")}</span>
                    <button type="button" class="ot-company-btn is-primary" data-name="markets-sign-in" onClick={() => { closeMarkets(); signIn(); }}>{translate("Sign in")}</button>
                  </Match>
                  <Match when={f().code === "no_data"}>
                    <span>{translate("No companies with stored fundamentals.")}</span>
                  </Match>
                </Switch>
                <Show when={f().detail}>{(d) => <span class="ot-company-muted" data-no-translate>{d()}</span>}</Show>
              </div>
            )}
          </Match>
          <Match when={true}>
            <div class="scr-open-section">{translatePlural(shown().length, { one: "{0} company", other: "{0} companies" })}</div>
            <For each={shown()}>
              {(c) => (
                <div role="option" class="scr-open-row with-description ot-markets-row" data-name="markets-company" onClick={() => open(c)}>
                  <span class="scr-open-row-text">
                    <span class="scr-open-row-title ot-markets-name" data-no-translate>{c.company_name}</span>
                    <span class="scr-open-row-description" data-no-translate>
                      {c.listing}
                      <ExchangeBadges exchanges={c.exchanges} />
                    </span>
                  </span>
                  <span class="ot-markets-cap ot-value" data-no-translate>{croreText(c.market_cap)}</span>
                </div>
              )}
            </For>
            <Show when={list().length > 0 && shown().length === 0}>
              <div class="scr-open-empty">{translate("Nothing matches this search")}</div>
            </Show>
          </Match>
        </Switch>
      </div>
    </Dialog>
  );
}
