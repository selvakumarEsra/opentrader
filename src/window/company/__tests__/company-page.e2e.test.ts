/*
 * The Company page end to end in jsdom (specs/fundamentals-view.md REQ-FUND-001): the window's Company command
 * ("open-company", as the account menu, the main series menu and the Stock panel send it) on the active chart's
 * symbol, the page in place of the charts, ← Chart, and the page following the chart's symbol. The hub is a stub
 * of the one command the page calls; the charts are a stand-in grid with panes and an active pane of its own.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { createComponent, createRoot, createSignal, For, type Setter } from "solid-js";
import { insert } from "solid-js/web";
import { closeCompany, companyStore, connectCompanyCommand, isIndianSymbol } from "../../../data/company-store";
import { emitAppEvent } from "../../../data/app-events";
import { DialogHost } from "../../../components/Dialogs";
import { CompanyArea } from "../CompanyArea";
import { annualRows, cellText, summaryValues } from "../derive";
import type { CompanyFundamentals } from "../types";
import { peTwenty } from "./fixtures/pe-twenty";
import { polycab } from "./fixtures/polycab";
import { saptak } from "./fixtures/saptak";

type HubAnswer = { status: "ok"; data: string };

const hub = vi.hoisted(() => ({
  /** The stub hub's answers by symbol; a symbol held back answers when `release` is called. */
  companies: new Map<string, string>(),
  held: new Map<string, () => void>(),
  calls: [] as string[],
}));

vi.mock("../../../bindings", () => ({
  commands: new Proxy(
    {},
    {
      get: (_t, name) =>
        name === "fetchCompany"
          ? (symbol: string) => {
              hub.calls.push(symbol);
              const body = hub.companies.get(symbol);
              const answer: HubAnswer = { status: "ok", data: body ?? "{}" };
              if (!hub.held.has(symbol)) return Promise.resolve(answer);
              return new Promise<HubAnswer>((resolve) => hub.held.set(symbol, () => resolve(answer)));
            }
          : () => Promise.reject(new Error(`stub hub: ${String(name)} is not part of this test`)),
    },
  ),
  events: new Proxy({}, { get: () => ({ listen: () => Promise.resolve(() => {}), emit: () => Promise.resolve() }) }),
}));

hub.companies.set("NSE:POLYCAB", JSON.stringify(polycab));
hub.companies.set("BSE:506906", JSON.stringify(saptak));
hub.companies.set("NSE:PETWENTY", JSON.stringify(peTwenty));

/** A stand-in chart grid: one cell per pane, the active one marked; a click makes a pane active. */
function ChartGrid(props: { panes: string[]; active: number; onPick: (i: number) => void }) {
  const grid = document.createElement("div");
  grid.dataset.name = "chart-grid";
  const cells = createComponent(For<string[], HTMLElement>, {
    get each() {
      return props.panes;
    },
    children: (p, i) => {
      const cell = document.createElement("button");
      cell.dataset.pane = p;
      cell.textContent = p;
      cell.addEventListener("click", () => props.onPick(i()));
      insert(cell, () => (i() === props.active ? " (active)" : ""), null);
      return cell;
    },
  });
  insert(grid, cells);
  return grid;
}

type Window = { root: HTMLElement; setActive: Setter<number>; setSymbols: Setter<string[]>; dispose: () => void };

/** The window as App.tsx builds it: the command wired to the active pane's symbol, the charts inside CompanyArea. */
function openWindow(symbols: string[], active = 0): Window {
  const root = document.createElement("div");
  document.body.appendChild(root);
  return createRoot((dispose) => {
    const [panes, setSymbols] = createSignal(symbols);
    const [activePane, setActive] = createSignal(active);
    connectCompanyCommand(() => panes()[activePane()]);
    const charts = createComponent(ChartGrid, {
      get panes() {
        return panes();
      },
      get active() {
        return activePane();
      },
      onPick: setActive,
    });
    insert(root, createComponent(CompanyArea, { children: charts }));
    insert(root, createComponent(DialogHost, {}));
    return { root, setActive, setSymbols, dispose: () => { dispose(); root.remove(); } };
  });
}

const page = () => document.querySelector<HTMLElement>("[data-name=company-page]");
const grid = () => document.querySelector<HTMLElement>("[data-name=chart-grid]");
const count = (text: string) => document.body.textContent!.split(text).length - 1;

let current: Window | null = null;
afterEach(() => {
  closeCompany();
  current?.dispose();
  current = null;
  hub.calls.length = 0;
  hub.held.clear();
});

async function reqFund001A1() {
  current = openWindow(["NSE:POLYCAB", "BSE:506906"]);
  // The second pane becomes the active chart, as a click on it does.
  grid()!.querySelector<HTMLElement>("[data-pane='BSE:506906']")!.click();
  const gridBefore = grid()!;
  const cellsBefore = [...gridBefore.children];
  expect(gridBefore.textContent).toBe("NSE:POLYCABBSE:506906 (active)");

  emitAppEvent("open-company");

  const bar = page()!.querySelector(".company-topbar")!;
  expect(bar.querySelector("button")!.textContent!.trim()).toBe("← Chart");
  expect(bar.querySelector(".company-label")!.textContent).toBe("Company");
  expect(bar.querySelector(".company-ticker")!.textContent).toBe("BSE:506906");
  expect(bar.querySelector(".company-badge")!.textContent).toBe("From your database");
  // The charts are hidden under the page, not taken down.
  expect(gridBefore.isConnected).toBe(true);
  const hiddenCharts = gridBefore.closest(".company-charts") as HTMLElement;
  // Laid out at their size (not display: none, which would resize every chart to 0×0), only invisible.
  expect(hiddenCharts.style.display).toBe("");
  expect(hiddenCharts.style.visibility).toBe("hidden");
  await vi.waitFor(() => expect(page()!.querySelector(".company-name")?.textContent).toBe("SAPTAK CHEM & BUSINESS LTD"));
  expect(hub.calls).toEqual(["BSE:506906"]);

  (bar.querySelector("button") as HTMLButtonElement).click();

  expect(page()).toBeNull();
  expect(companyStore.open()).toBe(false);
  // The same grid, the same panes and the same active pane as before the page opened.
  expect(grid()).toBe(gridBefore);
  expect([...grid()!.children]).toEqual(cellsBefore);
  expect(grid()!.textContent).toBe("NSE:POLYCABBSE:506906 (active)");
  expect((grid()!.closest(".company-charts") as HTMLElement).style.visibility).toBe("visible");
}

async function reqFund001A2() {
  current = openWindow(["US:NVDA"]);
  const before = count("Company pages are available for Indian stocks only.");

  emitAppEvent("open-company");
  await Promise.resolve();

  expect(count("Company pages are available for Indian stocks only.")).toBe(before + 1);
  expect(page()).toBeNull();
  expect(companyStore.open()).toBe(false);
  expect(hub.calls).toHaveLength(0);
}

/** The P&L figures the page shows for a company, as their cell texts. */
function plFigures(data: CompanyFundamentals): string[] {
  const basis = data.companies[0].basis;
  return annualRows(data, basis).rows.flatMap((r) => r.values.filter((v) => v !== null).map((v) => cellText(v, r.kind)));
}

async function reqFund001A3() {
  current = openWindow(["NSE:POLYCAB"]);
  emitAppEvent("open-company");
  await vi.waitFor(() => expect(page()!.querySelector(".company-name")?.textContent).toBe("POLYCAB INDIA LTD"));
  expect(page()!.textContent).toContain(plFigures(polycab).slice(-1)[0]);

  current.setSymbols(["BSE:506906"]);
  await vi.waitFor(() => expect(page()!.querySelector(".company-name")?.textContent).toBe("SAPTAK CHEM & BUSINESS LTD"));
  checkSaptakOnly();

  // An answer that arrives after the chart moved on is not shown: POLYCAB is held back, the chart goes to Saptak,
  // then POLYCAB's answer comes in.
  hub.held.set("NSE:POLYCAB", () => {});
  current.setSymbols(["NSE:POLYCAB"]);
  expect(page()!.querySelector(".company-name")).toBeNull();
  current.setSymbols(["BSE:506906"]);
  await vi.waitFor(() => expect(page()!.querySelector(".company-name")?.textContent).toBe("SAPTAK CHEM & BUSINESS LTD"));
  hub.held.get("NSE:POLYCAB")!();
  await new Promise((r) => setTimeout(r, 0));
  checkSaptakOnly();
  expect(hub.calls).toEqual(["NSE:POLYCAB", "BSE:506906", "NSE:POLYCAB", "BSE:506906"]);
}

function checkSaptakOnly() {
  const text = page()!.textContent!;
  expect(page()!.querySelector(".company-ticker")!.textContent).toBe("BSE:506906");
  expect(text).not.toContain("POLYCAB");
  // Saptak's figures (P&L Sales, Mar 2018) are on the page; none of POLYCAB's own P&L figures is.
  expect(text).toContain("1.33");
  const saptakFigures = new Set(plFigures(saptak));
  for (const f of plFigures(polycab).filter((f) => !saptakFigures.has(f))) expect(text).not.toContain(f);
}

describe("REQ-FUND-001 the Company page opens full-width for an Indian symbol and returns to the chart", () => {
  it("REQ-FUND-001.A1 BSE:506906: the top bar reads Company, BSE:506906, From your database; ← Chart restores the layout", reqFund001A1);
  it("REQ-FUND-001.A2 US:NVDA: the Indian-stocks-only notice once, and no request to the hub", reqFund001A2);
  it("an exchange with no ticker (NSE:, BSE:) is not a stock: no page, no request", () => {
    for (const s of ["NSE:", "BSE:", "NSE: "]) expect(isIndianSymbol(s)).toBe(false);
    expect(isIndianSymbol("NSE:POLYCAB")).toBe(true);
  });
  it("REQ-FUND-001.A3 NSE:POLYCAB → BSE:506906 while open: Saptak's name and figures, nothing of POLYCAB", reqFund001A3);
});

/** The Summary's rows as "label: value". */
const summaryRows = () =>
  [...page()!.querySelectorAll("#summary .summary-row")].map((r) => [...r.children].map((c) => c.textContent).join(": "));

/** Opens the Company page for a symbol and waits for its Summary. */
async function openCompany(symbol: string) {
  current = openWindow([symbol]);
  emitAppEvent("open-company");
  await vi.waitFor(() => expect(page()!.querySelector("#summary")).not.toBeNull());
}

async function reqFund003A1() {
  await openCompany("BSE:506906");
  const header = page()!.querySelector(".company-header")!;
  expect(header.querySelector("h1")!.textContent).toBe("SAPTAK CHEM & BUSINESS LTD");
  expect(header.querySelector(".company-price")!.textContent).toBe("₹ 32.62");
  expect(header.querySelector(".company-listing")!.textContent).toBe("BSE: 506906 · Face value ₹ 10.00");
  expect([...header.querySelectorAll("button")].map((b) => b.textContent)).toEqual(["Add to watchlist", "Export to Excel", "Open chart"]);
  expect([...page()!.querySelectorAll("nav[aria-label=Sections] a")].map((a) => a.textContent)).toEqual([
    "Summary", "Chart", "Quarters", "Profit & Loss", "Balance Sheet", "Cash Flow", "Ratios",
  ]);
  expect(summaryRows()).toEqual([
    "Market Cap: ₹ 10.02 Cr",
    "Current Price: ₹ 32.62",
    "Face Value: ₹ 10.00",
    "Stock P/E: —",
    "Net Profit (TTM): ₹ -0.29 Cr",
    "Net Worth (Mar 2026): ₹ -1.51 Cr",
    "Borrowings (Mar 2026): ₹ 2.65 Cr",
    "Cash & Bank (Mar 2026): ₹ 0.25 Cr",
  ]);
}

async function reqFund003A2() {
  await openCompany("NSE:PETWENTY");
  expect(summaryRows()).toContain("Net Profit (TTM): ₹ 50.00 Cr");
  expect(summaryRows()).toContain("Stock P/E: 20.00");
}

async function reqFund003A3() {
  await openCompany("BSE:506906");
  const scroller = page()!.closest<HTMLElement>(".company-page") ?? page()!;
  const tabs = () => [...page()!.querySelectorAll<HTMLAnchorElement>("nav[aria-label=Sections] a")];
  const currentTabs = () => tabs().filter((a) => a.getAttribute("aria-current") === "true").map((a) => a.textContent);
  expect(currentTabs()).toEqual(["Summary"]);

  // A 600 px scroll area; the sections laid out so the Balance Sheet heading sits 100 px from its top, filling the
  // screen, while the end of the tall Profit & Loss section is still in the top half.
  const tops: Record<string, number> = { summary: -2400, chart: -2000, quarters: -1500, pl: -900, bs: 100, cf: 1200, ratios: 1800 };
  const rect = (top: number) => ({ top, bottom: top + 500, left: 0, right: 0, width: 0, height: 500, x: 0, y: top, toJSON: () => ({}) }) as DOMRect;
  vi.spyOn(scroller, "getBoundingClientRect").mockReturnValue(rect(0));
  Object.defineProperty(scroller, "clientHeight", { configurable: true, value: 600 });
  for (const [id, top] of Object.entries(tops)) {
    const el = page()!.querySelector<HTMLElement>(`#${id}`);
    if (el) vi.spyOn(el, "getBoundingClientRect").mockReturnValue(rect(top));
  }
  try {
    scroller.dispatchEvent(new Event("scroll"));

    expect(currentTabs()).toEqual(["Balance Sheet"]);
    const bs = tabs().find((a) => a.textContent === "Balance Sheet")!;
    expect(bs.classList.contains("company-nav-tab-active")).toBe(true);
    expect(tabs().filter((a) => a.classList.contains("company-nav-tab-active"))).toEqual([bs]);
  } finally {
    vi.restoreAllMocks();
  }
}

/** A Summary value with a missing input is "—", never 0 or a partial sum. */
function summaryMissingInputs() {
  const base = saptak as CompanyFundamentals;
  const without = (statement: string, item: string, last: boolean) => {
    const d = structuredClone(base);
    const rows = d.financials.standalone![statement as "balance_sheet"]!;
    const ends = rows.filter((r) => r.item === item).map((r) => r.period_end).sort();
    const drop = last ? ends[ends.length - 1] : ends[ends.length - 2];
    d.financials.standalone![statement as "balance_sheet"] = rows.filter((r) => !(r.item === item && r.period_end === drop));
    return summaryValues(d, "standalone");
  };
  expect(without("balance_sheet", "borrowings", true).borrowings).toBeNull();
  expect(without("balance_sheet", "cash_and_bank", true).cash).toBeNull();
  expect(without("balance_sheet", "reserves", true).netWorth).toBeNull();
  const gap = without("results_quarterly", "net_profit", false);
  expect(gap.ttmProfit).toBeNull();
  expect(gap.pe).toBeNull();
}

describe("REQ-FUND-003 the header and Summary show the company's key values", () => {
  it("a Summary value with a missing input is — (borrowings, cash, reserves, a quarter's net profit)", summaryMissingInputs);
  it("REQ-FUND-003.A1 Saptak: header price line, actions, section nav and the eight Summary values", reqFund003A1);
  it("REQ-FUND-003.A2 market cap 1000 and TTM net profit 50: Stock P/E 20.00", reqFund003A2);
  it("REQ-FUND-003.A3 the Balance Sheet scrolled into view is the current nav entry", reqFund003A3);
});

/** The Price card of the open page, once the company has loaded. */
async function openPriceCard(symbol: string): Promise<HTMLElement> {
  current = openWindow([symbol]);
  emitAppEvent("open-company");
  await vi.waitFor(() => expect(page()!.querySelector("section#chart")).not.toBeNull());
  return page()!.querySelector<HTMLElement>("section#chart")!;
}

const xLabels = (card: HTMLElement) => [...card.querySelectorAll("svg text.price-x")].map((t) => t.textContent);
const valueLabels = (card: HTMLElement) => [...card.querySelectorAll("svg text.price-value")].map((t) => t.textContent);

async function reqFund004A1() {
  const card = await openPriceCard("BSE:506906");
  expect(card.querySelector("h2")!.textContent).toBe("Price");
  expect(card.querySelector(".company-muted")!.textContent).toBe("Year-end price, Mar 2018 to Mar 2026, and the current price (₹)");
  const svg = card.querySelector("svg")!;
  expect(svg.getAttribute("viewBox")).toBe("0 0 1000 250");
  expect(svg.getAttribute("aria-label")).toBe("Year-end share price, March 2018 to March 2026, and the current price");
  expect(svg.querySelectorAll("circle")).toHaveLength(10);
  expect(xLabels(card)).toEqual([
    "Mar 2018", "Mar 2019", "Mar 2020", "Mar 2021", "Mar 2022", "Mar 2023", "Mar 2024", "Mar 2025", "Mar 2026", "Now",
  ]);
  expect(valueLabels(card)).toEqual(["14.87", "6.12", "2.95", "2.87", "2.87", "2.82", "3.75", "3.20", "44.03", "32.62"]);
  // The geometry of the design's snapshot: the series and the value axis 0…50 in steps of 10.
  expect(svg.querySelector("path.price-series")!.getAttribute("d")).toBe(
    "M95.0 156.5 L191.1 188.0 L287.2 199.4 L383.3 199.7 L479.4 199.7 L575.6 199.8 L671.7 196.5 L767.8 198.5 L863.9 51.5 L960.0 92.6",
  );
  expect([...svg.querySelectorAll("text.price-axis")].map((t) => t.textContent)).toEqual(["0", "10", "20", "30", "40", "50"]);
}

async function reqFund004A2() {
  const saptakCard = await openPriceCard("BSE:506906");
  // Saptak's first stored year, Mar 2017, has no price: the chart starts at Mar 2018.
  expect(xLabels(saptakCard)).not.toContain("Mar 2017");
  expect(xLabels(saptakCard)[0]).toBe("Mar 2018");
  closeCompany();
  current!.dispose();

  // A company with no year-end prices at all: only the "Now" point.
  const standalone = saptak.financials.standalone!;
  const noPrices: CompanyFundamentals = { ...saptak, financials: { standalone: { ...standalone, market: [] } } };
  hub.companies.set("BSE:000001", JSON.stringify(noPrices));
  const card = await openPriceCard("BSE:000001");
  expect(card.querySelectorAll("svg circle")).toHaveLength(1);
  expect(xLabels(card)).toEqual(["Now"]);
  expect(valueLabels(card)).toEqual(["32.62"]);
  expect(card.querySelector(".company-muted")!.textContent).toBe("Year-end price and the current price (₹)");
}

describe("REQ-FUND-004 the Price card charts the year-end prices and the current price", () => {
  it("REQ-FUND-004.A1 Saptak price chart: 10 points, Mar 2018 14.87 … Mar 2026 44.03, then Now 32.62", reqFund004A1);
  it("REQ-FUND-004.A2 no point for a year without a price (Saptak's Mar 2017)", reqFund004A2);
});
