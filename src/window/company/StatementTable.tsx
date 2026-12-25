/*
 * One statement table of the company page (specs/fundamentals-view.md REQ-FUND-VIEW-006): its periods oldest first,
 * values with 2 decimals and percentages whole, negative values in the down colour, "—" for a missing value. The
 * label column stays put while the periods scroll sideways.
 */
import { For } from "solid-js";
import { cellText, periodLabel } from "../../data/company-page";
import type { Table } from "../../data/company-fundamentals";
import { translate } from "../../i18n/translator";

export function StatementTable(props: { table: Table; corner: string }) {
  return (
    <div class="ot-company-table-wrap">
      <table class="ot-company-table">
        <thead>
          <tr>
            <th scope="col" class="ot-company-label">{props.corner ? translate(props.corner) : ""}</th>
            <For each={props.table.periods}>{(p) => <th scope="col">{periodLabel(p)}</th>}</For>
          </tr>
        </thead>
        <tbody>
          <For each={props.table.rows}>
            {(r) => (
              <tr classList={{ "is-strong": !!r.strong }}>
                <th scope="row" class="ot-company-label">{translate(r.label)}</th>
                <For each={r.values}>
                  {(v) => (
                    <td class="ot-value" classList={{ "is-missing": v === null, "is-negative": v !== null && v < 0 }} data-no-translate>
                      {cellText(v, r.kind)}
                    </td>
                  )}
                </For>
              </tr>
            )}
          </For>
        </tbody>
      </table>
    </div>
  );
}
