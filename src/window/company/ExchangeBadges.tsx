/*
 * The exchanges a company is listed on, as badges (specs/fundamentals-view.md REQ-FUND-VIEW-012): exchange names are
 * data, so they are not translated.
 */
import { For } from "solid-js";
import { exchangeBadges } from "../../data/company-page";

export function ExchangeBadges(props: { exchanges: readonly string[] | null | undefined }) {
  return (
    <For each={exchangeBadges(props.exchanges)}>
      {(e) => (
        <span class="ot-exchange-badge" data-name="exchange-badge" data-no-translate>
          {e}
        </span>
      )}
    </For>
  );
}
