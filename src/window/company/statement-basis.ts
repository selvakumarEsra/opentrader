/*
 * The basis the statement tables show (REQ-FUND-005): one choice for all five tables, so "View Standalone" beside any
 * header switches every table. Consolidated when the hub has it, standalone otherwise.
 */
import { createSignal } from "solid-js";
import { availableBases, statementTables } from "./derive";
import type { Basis, CompanyFundamentals } from "./types";

export function createStatementBasis(data: () => CompanyFundamentals) {
  const [chosen, setChosen] = createSignal<Basis | null>(null);
  const bases = () => availableBases(data());
  // A choice the next company has no data for falls back to its default.
  const basis = (): Basis => {
    const c = chosen();
    return c && bases().includes(c) ? c : (bases()[0] ?? "consolidated");
  };
  const other = (): Basis | null => bases().find((b) => b !== basis()) ?? null;
  // Read once per change by the component's <For>, so a plain accessor is enough.
  const tables = () => statementTables(data(), basis());
  return {
    basis,
    other,
    tables,
    toggle: () => {
      const o = other();
      if (o) setChosen(o);
    },
  };
}
