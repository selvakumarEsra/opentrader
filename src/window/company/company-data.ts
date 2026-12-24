/*
 * The Company page's data from the owner's market-data hub (REQ-FUND-002): the request is made on the Rust side
 * (src-tauri/src/company_data.rs), which holds the hub's token; this side gets the hub's JSON answer, or why there is
 * none and what the page then says.
 */
import { commands, type HubError } from "../../bindings";
import type { AppSettingsTabId } from "../header/AppSettingsDialog";
import { hubErrorMessage } from "../header/app-settings/io";

export type CompanyLoad = { status: "ok"; data: unknown } | { status: "error"; error: HubError };

/** The hub's raw fundamentals of an NSE or BSE stock (`NSE:POLYCAB`, `BSE:506906`), parsed. */
export async function fetchCompanyData(symbol: string): Promise<CompanyLoad> {
  const r = await commands.fetchCompany(symbol);
  if (r.status === "error") return r;
  try {
    return { status: "ok", data: JSON.parse(r.data) as unknown };
  } catch (e) {
    return { status: "error", error: { kind: "other", message: String(e) } };
  }
}

/** What the page shows instead of the company: the message, and the Settings tab to fix it in when there is one. */
export function companyDataNotice(e: HubError): { message: string; settingsTab: AppSettingsTabId | null } {
  return { message: hubErrorMessage(e), settingsTab: e.kind === "not_set_up" ? "company-data" : null };
}
