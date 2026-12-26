/*
 * The hub tier of the Indian symbols the owner's market data hub serves (specs/hub-live-stream.md REQ-HLS-005):
 * "realtime" while the hub's real-time session is up, "polled" while no hub stream runs (the hub's snapshots are
 * polled), "connecting" while the first real-time session is being made (the badge then shows no tier, at most
 * 20 s). The backend keeps it (src-tauri/crates/core/src/data/market_stream/hub.rs): a window reads it when it starts
 * and then follows its `hub-live-tier` events, so a window opened after the session came up shows "Real-time" at
 * once.
 *
 * The browser version has no backend tier: its page reads the hub's live data itself (src/web/hub-live.ts,
 * specs/web-build.md REQ-WEBB-022) and tells its tier by the same event.
 */
import { createSignal } from "solid-js";
import { commands, events, type HubTier } from "../../bindings";
import { hubBaseUrl, isHubWeb } from "./session";

/** The exchanges the hub serves (INDIA-DOC's). */
export const HUB_EXCHANGES = ["NSE", "BSE", "NFO", "BFO", "MCX", "CDS", "BCD"];

const [tier, setTier] = createSignal<HubTier>("polled");
export { tier as hubTier };

/** An Indian exchange's symbol while the hub is set: the hub serves it when no data plugin does. */
export function isHubSymbol(symbol: string | null | undefined): boolean {
  if (!symbol || hubBaseUrl() === null) return false;
  const [exchange, ticker] = symbol.trim().toUpperCase().split(":");
  return !!ticker && HUB_EXCHANGES.includes(exchange);
}

let started = false;

/** Reads the tier once and follows it (each window calls it when it starts). */
export function initHubTier(): void {
  if (started) return;
  started = true;
  void events.hubLiveTier.listen(({ payload }) => setTier(payload.tier)).catch(() => {});
  if (!isHubWeb()) void commands.hubLiveTier().then(setTier, () => {});
}
