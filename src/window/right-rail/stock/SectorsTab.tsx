/*
 * The Stock panel's Sectors tab (REQ-STOCK-008): the stock's industry (or another of its plates), its members ranked
 * by change, every column sortable, the stock's own row outlined. A row opens its symbol in the active chart. The
 * members' prices are read with the sector, and again every 30 s while shown; the rows on screen move with the live
 * quote of the symbols the app already streams.
 */
import { translateWith } from "../../../i18n/translator";
import { For, Show, createEffect, createMemo, createSignal, on, onCleanup } from "solid-js";
import { quoteFor } from "../../../data/quotes";
import { compact, fixed, isUnsupported, percent, priceDigits, sector as readSector, type Sector, type SectorMember } from "../../../data/stock-detail";

export const SECTOR_EVERY_MS = 30_000;
/** Rows shown before "More". */
export const FIRST_ROWS = 50;

type Key = "symbol" | "name" | "price" | "changePercent" | "volume" | "turnover";

/** The members sorted by `key`: text columns A→Z, numbers highest first unless `asc`; no value last. */
export function sortMembers(rows: readonly SectorMember[], key: Key, asc: boolean): SectorMember[] {
  const out = [...rows];
  out.sort((a, b) => {
    const x = a[key];
    const y = b[key];
    if (x == null && y == null) return 0;
    if (x == null) return 1;
    if (y == null) return -1;
    const c = typeof x === "string" ? x.localeCompare(String(y)) : (x as number) - (y as number);
    return asc ? c : -c;
  });
  return out;
}

/** A member with its live quote over the values read. */
function live(m: SectorMember): SectorMember {
  const q = quoteFor(m.symbol);
  if (!q) return m;
  return { ...m, price: q.last, changePercent: q.changePercent ?? m.changePercent, volume: q.volume ?? m.volume };
}

export function SectorsTab(props: { symbol: string; onOpen: (symbol: string) => void }) {
  const [plate, setPlate] = createSignal<string | undefined>(undefined);
  const [data, setData] = createSignal<Sector | null>(null);
  const [note, setNote] = createSignal<string | null>("Loading…");
  const [key, setKey] = createSignal<Key>("changePercent");
  const [asc, setAsc] = createSignal(false);
  const [all, setAll] = createSignal(false);
  const [menu, setMenu] = createSignal(false);

  createEffect(on(() => props.symbol, () => setPlate(undefined)));
  createEffect(
    on([() => props.symbol, plate], ([sym, p]) => {
      setNote("Loading…");
      setAll(false);
      let alive = true;
      const read = (first: boolean) =>
        readSector(sym, p)
          .then((s) => {
            if (!alive) return;
            setData(s);
            setNote(s.members.length ? null : "This sector lists no members.");
          })
          .catch((e: unknown) => {
            if (!alive || !first) return;
            setData(null);
            setNote(isUnsupported(e) ? "This symbol's data plugin gives no sectors." : e instanceof Error ? e.message : String(e));
          });
      read(true);
      const timer = setInterval(() => document.visibilityState === "visible" && read(false), SECTOR_EVERY_MS);
      onCleanup(() => {
        alive = false;
        clearInterval(timer);
      });
    }),
  );

  const rows = createMemo(() => sortMembers((data()?.members ?? []).map(live), key(), asc()));
  const shown = () => (all() ? rows() : rows().slice(0, FIRST_ROWS));
  const current = () => data()?.plates.find((p) => p.id === data()?.plate);
  const sortBy = (k: Key) => {
    if (key() === k) setAsc((a) => !a);
    else {
      setKey(k);
      setAsc(k === "symbol" || k === "name");
    }
  };
  const th = (k: Key, label: string) => (
    <button type="button" class="stock-th" classList={{ "is-sorted": key() === k }} onClick={() => sortBy(k)}>
      {label}
      {key() === k ? (asc() ? " ↑" : " ↓") : ""}
    </button>
  );

  return (
    <div class="stock-sectors">
      <div class="stock-chart-bar">
        <div class="stock-plate">
          <button type="button" class="stock-chip is-active" aria-haspopup="listbox" aria-expanded={menu()} disabled={(data()?.plates.length ?? 0) < 2} onClick={() => setMenu((m) => !m)}>
            {current()?.name ?? "Sector"}
            {(data()?.plates.length ?? 0) > 1 ? " ▾" : ""}
          </button>
          <Show when={menu() && data()}>
            <div class="stock-menu" role="listbox">
              <For each={data()!.plates}>
                {(p) => (
                  <button
                    type="button"
                    role="option"
                    aria-selected={p.id === data()!.plate}
                    class="stock-menu-item"
                    onClick={() => {
                      setMenu(false);
                      setPlate(p.id);
                    }}
                  >
                    {p.name} <span class="stock-muted">{p.kind}</span>
                  </button>
                )}
              </For>
            </div>
          </Show>
        </div>
        <span class="stock-spacer" />
        <Show when={data() && rows().length > FIRST_ROWS && !all()}>
          <button type="button" class="stock-link" onClick={() => setAll(true)}>More ›</button>
        </Show>
      </div>
      <Show when={!note()} fallback={<div class="stock-note">{note()}</div>}>
        <div class="stock-table" role="table">
          <div class="stock-table-row is-head" role="row">
            {th("symbol", "Symbol")}
            {th("name", "Name")}
            {th("price", "Price")}
            {th("changePercent", "% Chg")}
            {th("volume", "Volume")}
            {th("turnover", "Turnover")}
          </div>
          <For each={shown()}>
            {(m) => {
              const tone = () => (m.changePercent == null || m.changePercent === 0 ? "" : m.changePercent > 0 ? "is-up" : "is-down");
              return (
                <div
                  class="stock-table-row"
                  classList={{ "is-current": m.symbol === props.symbol }}
                  role="row"
                  tabIndex={0}
                  onClick={() => props.onOpen(m.symbol)}
                  onKeyDown={(e) => e.key === "Enter" && props.onOpen(m.symbol)}
                >
                  <span data-no-translate>{m.symbol.split(":").pop()}</span>
                  <span class="stock-ellipsis" title={m.name} data-no-translate>{m.name}</span>
                  <span class={tone()}>{fixed(m.price, priceDigits(m.price))}</span>
                  <span class={tone()}>{percent(m.changePercent, true)}</span>
                  <span>{compact(m.volume)}</span>
                  <span>{compact(m.turnover)}</span>
                </div>
              );
            }}
          </For>
        </div>
        <Show when={data() && data()!.total > data()!.members.length}>
          <div class="stock-muted">{translateWith("The first {0} of {1} members.", data()!.members.length, data()!.total)}</div>
        </Show>
      </Show>
    </div>
  );
}
