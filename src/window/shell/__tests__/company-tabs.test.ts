/*
 * Company tabs (specs/fundamentals-view.md REQ-FUND-VIEW-003, -008, -013): the window's tab operations driven
 * through createAppTabs, with the Tauri window side stubbed (no window to talk to in the test).
 */
import { beforeEach, describe, expect, it, vi } from "vitest";
import { createRoot } from "solid-js";

// The tabs, the closed-tab stack and the chart settings persist through localStorage: a map stands in for it.
const store = new Map<string, string>();
vi.stubGlobal("localStorage", {
  getItem: (k: string) => store.get(k) ?? null,
  setItem: (k: string, v: string) => void store.set(k, String(v)),
  removeItem: (k: string) => void store.delete(k),
  clear: () => store.clear(),
  key: (i: number) => [...store.keys()][i] ?? null,
  get length() {
    return store.size;
  },
});
vi.mock("@tauri-apps/api/webviewWindow", () => ({ getAllWebviewWindows: async () => [], getCurrentWebviewWindow: () => ({ setFocus: async () => undefined }) }));
vi.mock("../window-bridge", () => ({
  closeCurrentWindow: vi.fn(),
  detachTabToWindow: vi.fn(() => true),
  isTauri: () => false,
  markClosingAfterMove: vi.fn(),
  reopenClosedWindow: vi.fn(),
  takeDetachPayload: () => null,
}));
vi.mock("../shell-bus", () => ({
  findStripAt: vi.fn(async () => ({ label: "other", index: 0 })),
  reopenTabIn: vi.fn(),
  screenToClient: (x: number, y: number) => ({ x, y }),
  sendTabTo: vi.fn(async () => true),
}));
vi.mock("../../../embed/config", () => ({ embedConfig: () => null }));

const { createAppTabs } = await import("../app-tabs");
const { companyTabLabel, isChartTab, loadTabs, makeTab, saveTabs, tabTitle } = await import("../tabs");
const { bindCompanyTabs, openCompanyPage } = await import("../../../data/company-page");
const bridge = await import("../window-bridge");

type Tabs = ReturnType<typeof createAppTabs>;

/** A window holding one chart tab on NSE:RELIANCE 1W with a study, its screener and watchlist panel open. */
function windowWithChart<T>(run: (tabs: Tabs) => T): T {
  store.clear();
  const chart = { ...makeTab({ symbol: "NSE:RELIANCE", interval: "1W", indicators: ["volume", "rsi"] }), panels: { rail: "base", screener: true, editor: false, journal: false } };
  saveTabs("main", [chart], chart.id);
  return createRoot((dispose) => {
    const out = run(createAppTabs("main"));
    dispose();
    return out;
  });
}

beforeEach(() => store.clear());

// ── REQ-FUND-VIEW-003 ────────────────────────────────────────────────────

function reqFundView003A1(): void {
  windowWithChart((t) => {
    const other = makeTab();
    t.setTabs([...t.tabs(), other]);
    const chart = t.tabs()[0];
    // The screener's name link goes through the bound opener, with the listing upper-cased.
    bindCompanyTabs(t.openCompanyTab);
    openCompanyPage("nse:polycab", "POLYCAB INDIA LTD");
    const ids = t.tabs().map((x) => x.id);
    expect(ids).toHaveLength(3);
    const company = t.tabs()[1];
    expect(company.company).toEqual({ listing: "NSE:POLYCAB", name: "POLYCAB INDIA LTD", fromTab: chart.id });
    expect(tabTitle(company)).toBe("POLYCAB");
    expect(t.activeTabId()).toBe(company.id);
    expect(t.tabs()[2].id).toBe(other.id);
    // A row's price cell switches the chart: a symbol change on the chart tab opens no tab.
    t.activateTab(chart.id);
    t.patchActivePane({ symbol: "NSE:POLYCAB" });
    expect(t.tabs()).toHaveLength(3);
    expect(t.activeTab().panes[0].symbol).toBe("NSE:POLYCAB");
  });
}

function reqFundView003A3(): void {
  windowWithChart((t) => {
    const before = t.tabs()[0];
    t.openCompanyTab("NSE:POLYCAB", "POLYCAB INDIA LTD");
    // The source tab is the same tab: symbol, interval, studies and drawings' keys (its panes) untouched.
    const after = t.tabs().find((x) => x.id === before.id)!;
    expect(after).toBe(before);
    expect(after.panes[0]).toMatchObject({ symbol: "NSE:RELIANCE", interval: "1W", indicators: ["volume", "rsi"] });
    // The company tab draws no chart: no grid is built for it.
    const companyId = t.activeTabId();
    expect(isChartTab(t.activeTab())).toBe(false);
    // Same company again: its tab is shown, not a second one.
    t.activateTab(before.id);
    t.openCompanyTab("NSE:POLYCAB", "POLYCAB INDIA LTD");
    expect(t.tabs().filter((x) => x.company?.listing === "NSE:POLYCAB")).toHaveLength(1);
    expect(t.activeTabId()).toBe(companyId);
    // Another company: a second company tab.
    t.openCompanyTab("BSE:506906", "SOME CO");
    expect(t.tabs().filter((x) => x.company)).toHaveLength(2);
  });
  // A window restored on a company tab mounts no grid for it.
  store.clear();
  const chart = makeTab();
  const company = { ...makeTab({ isChart: false }), company: { listing: "NSE:POLYCAB", name: "P", fromTab: chart.id } };
  saveTabs("main", [chart, company], company.id);
  createRoot((dispose) => {
    expect(createAppTabs("main").gridTabIds()).toEqual([]);
    dispose();
  });
}

function reqFundView003A6(): void {
  windowWithChart((t) => {
    t.openCompanyTab("NSE:POLYCAB", "POLYCAB INDIA LTD");
    const id = t.activeTabId();
    // It closes like any tab: through the strip's close, recorded for "Reopen closed tab".
    t.closeTab(id);
    expect(t.tabs().some((x) => x.company)).toBe(false);
    expect(store.get("ot:closed-stack")).toContain("NSE:POLYCAB");
  });
}

// ── REQ-FUND-VIEW-008 ────────────────────────────────────────────────────

function reqFundView008A2(): void {
  windowWithChart((t) => {
    const chart = t.tabs()[0];
    t.openCompanyTab("BSE:506906", "SOME CO");
    const company = t.activeTabId();
    // Open chart: the chart tab it came from, at its interval; the company tab stays.
    t.activateTab(t.chartTabFor(company));
    t.patchActivePane({ symbol: "BSE:506906" });
    expect(t.activeTabId()).toBe(chart.id);
    expect(t.activeTab().panes[0]).toMatchObject({ symbol: "BSE:506906", interval: "1W" });
    expect(t.tabs().some((x) => x.id === company)).toBe(true);
    // That chart tab gone: the window's first chart tab.
    const second = makeTab();
    t.setTabs([...t.tabs(), second]);
    t.setTabs(t.tabs().filter((x) => x.id !== chart.id));
    expect(t.chartTabFor(company)).toBe(second.id);
  });
}

// ── REQ-FUND-VIEW-013 ────────────────────────────────────────────────────

function reqFundView013A1(): void {
  expect(companyTabLabel({ listing: "NSE:POLYCAB", name: "POLYCAB INDIA LTD", fromTab: "" })).toBe("POLYCAB");
  expect(companyTabLabel({ listing: "BSE:506906", name: "X", fromTab: "" })).toBe("506906");
  windowWithChart((t) => {
    t.openCompanyTab("NSE:POLYCAB", "POLYCAB INDIA LTD");
    const tab = t.activeTab();
    // Its tooltip is the name; it is not a chart (no chart toolbars).
    expect(tab.company!.name).toBe("POLYCAB INDIA LTD");
    expect(tab.isChart).toBe(false);
  });
}

function reqFundView013A2(): void {
  windowWithChart((t) => {
    const chart = t.tabs()[0];
    t.openCompanyTab("NSE:POLYCAB", "POLYCAB INDIA LTD");
    const company = t.activeTab();
    expect(company.panels).toMatchObject({ rail: "base", screener: true });
    // Its own panels after that: closing the screener there leaves the chart tab's open.
    t.patchTab(company.id, { panels: { ...company.panels!, screener: false } });
    expect(t.tabs().find((x) => x.id === chart.id)!.panels!.screener).toBe(true);
  });
}

function reqFundView013A3(): Promise<void> {
  return windowWithChart((t) => {
    t.openCompanyTab("NSE:POLYCAB", "POLYCAB INDIA LTD");
    t.setTabs([...t.tabs(), makeTab()]);
    const id = t.activeTabId();
    const at = t.tabs().findIndex((x) => x.id === id);
    t.closeTab(id);
    return t.reopenClosed().then(() => {
      const back = t.tabs()[at];
      expect(back.company?.listing).toBe("NSE:POLYCAB");
      expect(t.activeTabId()).toBe(back.id);
    });
  });
}

function reqFundView013A4(): void {
  const chart = makeTab();
  const polycab = { ...makeTab({ isChart: false }), company: { listing: "NSE:POLYCAB", name: "POLYCAB INDIA LTD", fromTab: chart.id } };
  const bse = { ...makeTab({ isChart: false }), company: { listing: "BSE:506906", name: "SOME CO", fromTab: chart.id } };
  saveTabs("main", JSON.parse(JSON.stringify([chart, polycab, bse])), polycab.id);
  const restored = loadTabs("main");
  expect(restored.tabs.map((x) => x.id)).toEqual([chart.id, polycab.id, bse.id]);
  expect(restored.tabs.map((x) => x.company?.listing ?? null)).toEqual([null, "NSE:POLYCAB", "BSE:506906"]);
  expect(restored.tabs.map((x) => x.isChart)).toEqual([true, false, false]);
  expect(restored.activeId).toBe(polycab.id);
}

function reqFundView013A5(): Promise<void> {
  return windowWithChart((t) => {
    t.setTabs([...t.tabs(), makeTab()]);
    t.openCompanyTab("NSE:POLYCAB", "POLYCAB INDIA LTD");
    const id = t.activeTabId();
    const count = t.tabs().length;
    // No Duplicate, no Move to new window, no drag-out to a window.
    t.duplicateTab(id);
    t.detachTab(id, 10, 10);
    expect(t.tabs()).toHaveLength(count);
    expect(bridge.detachTabToWindow).not.toHaveBeenCalled();
    return t.dropTabOnWindow(id, 10, 10).then((moved) => {
      expect(moved).toBe(false);
      // Closing the last chart tabs beside it opens a new chart tab.
      for (const x of t.tabs().filter(isChartTab)) t.closeTab(x.id);
      expect(t.tabs().some(isChartTab)).toBe(true);
      expect(t.tabs().some((x) => x.id === id)).toBe(true);
    });
  });
}

describe("company tabs", () => {
  it("REQ-FUND-VIEW-003.A1: a name opens its company tab right after the current one, shown; a price click opens none", reqFundView003A1);
  it("REQ-FUND-VIEW-003.A3: the source chart tab is untouched; one tab per company, another company opens another", reqFundView003A3);
  it("REQ-FUND-VIEW-003.A6: the company tab closes like any tab", reqFundView003A6);
  it("REQ-FUND-VIEW-008.A2: Open chart shows the chart tab it came from at its interval; the company tab stays", reqFundView008A2);
  it("REQ-FUND-VIEW-013.A1: the tab reads the listing's ticker, the name as tooltip, and is no chart", reqFundView013A1);
  it("REQ-FUND-VIEW-013.A2: it opens with the opener's screener and right panel, then keeps its own", reqFundView013A2);
  it("REQ-FUND-VIEW-013.A3: closed, it comes back with Reopen closed tab in its place", reqFundView013A3);
  it("REQ-FUND-VIEW-013.A4: the window's company tabs are saved and restored in place, with the active tab", reqFundView013A4);
  it("REQ-FUND-VIEW-013.A5: no duplicate, no move to another window; the window keeps a chart tab", reqFundView013A5);
});
