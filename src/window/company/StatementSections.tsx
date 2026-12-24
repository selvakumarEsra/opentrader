/*
 * The Company page's five statement tables (REQ-FUND-005): Quarterly Results, Profit & Loss, Balance Sheet, Cash
 * Flows and Ratios, sharing one basis so the switch link of any table switches them all.
 */
import { For } from "solid-js";
import { createStatementBasis } from "./statement-basis";
import { StatementTable } from "./StatementTable";
import type { CompanyFundamentals } from "./types";

export function StatementSections(props: { data: CompanyFundamentals }) {
  const view = createStatementBasis(() => props.data);
  return (
    <For each={view.tables()}>
      {(t) => <StatementTable table={t} basis={view.basis()} other={view.other()} onSwitch={view.toggle} />}
    </For>
  );
}
