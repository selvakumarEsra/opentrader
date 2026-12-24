/*
 * The Company page's state (specs/fundamentals-view.md REQ-FUND-001): whether it is open, the stock it shows and that
 * stock's data from the owner's hub. The page is for NSE and BSE stocks only: for any other symbol the command says
 * so once and sends no request. While it is open it follows the active chart's symbol; the previous company's data is
 * dropped before the next request, and an answer that comes back after the symbol changed again is thrown away.
 */
import { createEffect, createSignal, on, onCleanup } from "solid-js";
import type { HubError } from "../bindings";
import { showNotice } from "../components/Dialogs";
import { onAppEvent } from "./app-events";
import { fetchCompanyData } from "../window/company/company-data";
import { parseCompany, type CompanyFundamentals } from "../window/company/types";

/** What the page shows for its stock. `unsupported`: the chart moved to a stock that has no company page. */
export type CompanyState =
  | { status: "loading" }
  | { status: "ok"; data: CompanyFundamentals }
  | { status: "error"; error: HubError }
  | { status: "unsupported" };

/** An NSE or BSE stock ("NSE:POLYCAB", "BSE:506906"): the stocks the hub has company data for. */
export function isIndianSymbol(symbol: string): boolean {
  return /^(NSE|BSE):\S+$/.test(symbol);
}

const [open, setOpen] = createSignal(false);
const [symbol, setSymbol] = createSignal<string | null>(null);
const [load, setLoad] = createSignal<CompanyState>({ status: "loading" });
/** The latest request: an answer to an older one is for a symbol the page no longer shows. */
let request = 0;

function show(next: string) {
  const id = ++request;
  setSymbol(next);
  if (!isIndianSymbol(next)) {
    setLoad({ status: "unsupported" });
    return;
  }
  setLoad({ status: "loading" });
  void fetchCompanyData(next)
    .then((r): CompanyState => {
      if (r.status === "error") return r;
      const data = parseCompany(r.data);
      return data ? { status: "ok", data } : { status: "error", error: { kind: "other", message: "the answer is not a company's fundamentals" } };
    })
    .catch((e: unknown): CompanyState => ({ status: "error", error: { kind: "other", message: String(e) } }))
    .then((s) => {
      if (id === request) setLoad(s);
    });
}

/** The Company command on the active chart's symbol: the page opens for an NSE or BSE stock; for any other symbol
 *  (or none) a notice says company pages are for Indian stocks only, and no request is made. */
export function openCompany(active: string | null | undefined): boolean {
  if (!active || !isIndianSymbol(active)) {
    showNotice({ title: "Company", text: "Company pages are available for Indian stocks only." });
    return false;
  }
  setOpen(true);
  show(active);
  return true;
}

/** ← Chart: the charts are shown again; they stayed mounted under the page, so they are as they were. */
export function closeCompany(): void {
  request++;
  setOpen(false);
  setSymbol(null);
  setLoad({ status: "loading" });
}

/** The active chart's symbol changed: an open page shows that stock instead. */
export function followSymbol(active: string | null | undefined): void {
  if (!open() || !active || active === symbol()) return;
  show(active);
}

/** The window's Company command ("open-company": account menu, main series menu, Stock panel) on the active chart's
 *  symbol, and an open page following that symbol. Called once by the window, inside its component. */
export function connectCompanyCommand(active: () => string | null | undefined): void {
  onCleanup(onAppEvent("open-company", () => openCompany(active())));
  createEffect(on(active, (s) => followSymbol(s)));
}

export const companyStore = { open, symbol, load };
