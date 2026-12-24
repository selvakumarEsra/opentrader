/* One statement table of the Company page (REQ-FUND-005), built to specs/fundamentals-view.design.html. */
import { For, Show } from "solid-js";
import { basisText, cellText, switchText, type StatementTableModel } from "./derive";
import type { Basis } from "./types";
import "./statement-table.css";

export function StatementTable(props: {
  table: StatementTableModel;
  basis: Basis;
  /** The other basis, when the hub has it: a link beside the header switches every table to it. */
  other: Basis | null;
  onSwitch: () => void;
}) {
  return (
    <section id={props.table.id} class="company-card">
      <div class="company-card-head">
        <h2>{props.table.title}</h2>
        <Show when={props.table.namesBasis} fallback={<span class="company-muted">Figures in ₹ crore</span>}>
          <span class="company-muted">
            {basisText(props.basis)}
            <Show when={props.other}>
              {(o) => (
                <>
                  {" / "}
                  <button type="button" class="company-link" onClick={() => props.onSwitch()}>
                    {switchText(o())}
                  </button>
                </>
              )}
            </Show>
          </span>
        </Show>
      </div>
      <div class="company-table-scroll">
        <table class="company-table">
          <thead>
            <tr>
              <th scope="col" class="company-table-label">₹ crore</th>
              <For each={props.table.headers}>
                {(h) => (
                  <th scope="col" class="company-table-num" style={{ width: `${80 / props.table.headers.length}%` }} data-no-translate>
                    {h}
                  </th>
                )}
              </For>
            </tr>
          </thead>
          <tbody>
            <For each={props.table.rows}>
              {(row) => (
                <tr classList={{ "company-table-total": !!row.total }}>
                  <th scope="row" class="company-table-label">{row.label}</th>
                  <For each={row.values}>
                    {(v) => (
                      <td class="company-table-num" data-no-translate>
                        <Show when={v !== null} fallback={<span class="company-muted">—</span>}>
                          {cellText(v, row.kind)}
                        </Show>
                      </td>
                    )}
                  </For>
                </tr>
              )}
            </For>
          </tbody>
        </table>
      </div>
    </section>
  );
}
