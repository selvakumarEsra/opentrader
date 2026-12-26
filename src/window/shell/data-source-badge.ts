/*
 * The title bar's data badge (specs/data-source-badge.md REQ-DATA-BADGE-001): the app's own data's delay or plan,
 * or, for a focused chart whose symbol a data plugin serves, that plugin as the source. The app cannot know a
 * plugin's delay (the plugin protocol does not say), so it shows none. For a hub symbol, the hub tier
 * (specs/hub-live-stream.md REQ-HLS-005).
 *
 * Kept apart from TabPanelActions so upstream's badge stays as it is there.
 */
import { cachedSymbolSessions } from "../../data/session/symbol-sessions";
import type { HubTier } from "../../bindings";

export type DataBadge = { label: string; tip: string; realtime: boolean };

/** Whether `symbol`'s bars come from a data plugin: its resolved sessions list the intervals it serves (reactive;
 *  false until they are resolved). */
export function servedByPlugin(symbol: string | null | undefined): boolean {
  return !!symbol && !!cachedSymbolSessions(symbol)?.intervals.length;
}

/** Whether the focused chart's bars come from a data plugin. A hub symbol's session lists its intervals too (the hub
 *  has no seconds bars), so for an Indian symbol while the hub is set (`hubSymbol`) a plugin serves it only when a
 *  plugin owns its exchange now (`pluginOwnsExchange`); else the hub does and the badge shows the hub tier
 *  (specs/hub-live-stream.md REQ-HLS-005; fixed 27/12/2026: it showed "Plugin data"). */
export function chartFromPlugin(s: { sessionIntervals: boolean; hubSymbol: boolean; pluginOwnsExchange: boolean }): boolean {
  return s.hubSymbol ? s.pluginOwnsExchange : s.sessionIntervals;
}

/** The badge's text and tooltip. `paid`: the paid tier is on (the badge opens the plan dialog). `hub`: the hub tier
 *  when the focused chart's symbol is the hub's (specs/hub-live-stream.md REQ-HLS-005); it has no delayed tier, and
 *  while its first real-time session is being made the badge shows none (empty label). */
export function dataBadge(s: { plugin: boolean; paid: boolean; realtimeActive: boolean; realtimeElsewhere: boolean; hub?: HubTier | null }): DataBadge {
  if (!s.plugin && s.hub) {
    if (s.hub === "realtime") return { label: "Real-time", tip: "Indian market data is real-time from the market data hub.", realtime: true };
    if (s.hub === "connecting") return { label: "", tip: "", realtime: false };
    return {
      label: "Polled (not live)",
      tip: "Indian market data is read from the market data hub every few seconds, not live. Click to see how to get real-time data.",
      realtime: false,
    };
  }
  if (s.plugin) {
    return {
      label: "Plugin data",
      tip: s.paid
        ? "This chart's data comes from a data plugin; any delay is the plugin's. Click for the app's own data plan."
        : "This chart's data comes from a data plugin; any delay is the plugin's.",
      realtime: false,
    };
  }
  if (!s.paid) return { label: "Delayed 15 min", tip: "Market data is delayed by 15 minutes.", realtime: false };
  if (s.realtimeActive) return { label: "Real-time", tip: "Market data is real-time.", realtime: true };
  if (s.realtimeElsewhere) return { label: "Real-time elsewhere", tip: "Real-time data is in use on another device. Click to use it here.", realtime: false };
  return { label: "Delayed 15 min", tip: "Market data is delayed by 15 minutes. Click for real-time data.", realtime: false };
}
