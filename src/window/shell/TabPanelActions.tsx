/*
 * TabPanelActions — the cluster between the tabs and the window controls in
 * the merged title bar (`tab-panel-actions`); we ship the
 * main-menu button (meatballs glyph for a signed-in user) which opens the
 * window's main menu (MainMenu).
 */
import { openMarkets } from "../../data/markets";
import { createEffect, createSignal, on, onMount, Show } from "solid-js";
import { Icon } from "../../components/Icon";
import { Tooltip } from "../../components/Tooltip";
import { MainMenu } from "./MainMenu";
import type { ThemeSetting } from "./app-theme";
import type { OpenedLink } from "../../data/deep-link";
import { updateReady } from "../../data/app-update";
import { zoom } from "../../data/app-zoom";
import { track } from "../../data/analytics";
import { isTauri, openNewWindow } from "./window-bridge";
import { PAID_ENABLED, initPaid, realtimeActive, realtimeElsewhere } from "../../data/paid/plan";
import { showPlanDialog } from "../paid/PlanDialog";
import { chartFromPlugin, dataBadge, servedByPlugin } from "./data-source-badge";
import { exchangeOwners } from "../../data/plugin-exchanges";
import { hubTier, initHubTier, isHubSymbol } from "../../data/hub/live";
import { maybeShowHubLiveNotice, showHubLiveNotice } from "../hub/hub-live-notice";

/** The web version (`vite --mode web`): its title bar links to the desktop app. */
const WEB_BUILD = import.meta.env.MODE === "web";
const DESKTOP_DOWNLOAD_URL = "https://opentrader.markets/download.html";

type Props = {
  /** Open App Settings (the main menu's Settings row). */
  onOpenAppSettings: () => void;
  onNewTab: () => void;
  /** "Reopen closed tab" / "Reopen closed window" (null: nothing to reopen). */
  reopenLabel?: string | null;
  onReopen: () => void;
  themeSetting: ThemeSetting;
  onThemeChange: (s: ThemeSetting) => void;
  onOpenLink: (link: OpenedLink) => void;
  /** The focused chart's symbol: a data plugin's shows as the badge's source (specs/data-source-badge.md). */
  chartSymbol?: () => string | null | undefined;
};

export function TabPanelActions(props: Props) {
  const [anchor, setAnchor] = createSignal<DOMRect | null>(null);
  const toggleMenu = (e: MouseEvent & { currentTarget: HTMLButtonElement }) =>
    setAnchor((cur) => (cur ? null : e.currentTarget.getBoundingClientRect()));
  // The Zoom row keeps the menu open: place it again under its button at the new zoom.
  createEffect(on(zoom, () => {
    const btn = document.querySelector<HTMLElement>(".tab-panel-actions .main-menu-button");
    if (anchor() && btn) setAnchor(btn.getBoundingClientRect());
  }, { defer: true }));
  const paid = PAID_ENABLED && isTauri();
  onMount(initPaid);
  onMount(initHubTier);
  // The focused chart's hub tier when its symbol is the hub's (specs/hub-live-stream.md REQ-HLS-005), else null.
  const fromPlugin = () => {
    const s = props.chartSymbol?.();
    const exchange = s?.includes(":") ? s.slice(0, s.indexOf(":")).toUpperCase() : "";
    return chartFromPlugin({ sessionIntervals: servedByPlugin(s), hubSymbol: isHubSymbol(s), pluginOwnsExchange: !!exchangeOwners()?.owner.has(exchange) });
  };
  const hub = () => {
    const s = props.chartSymbol?.();
    return isHubSymbol(s) && !fromPlugin() ? hubTier() : null;
  };
  const hubPolled = () => hub() === "polled";
  // A chart on a hub symbol without real-time: the hub admin notice, when due (REQ-HLS-006).
  createEffect(on(() => hub() !== null && props.chartSymbol?.(), (s) => { if (s) maybeShowHubLiveNotice(); }));
  const badge = () =>
    dataBadge({ plugin: fromPlugin(), paid, realtimeActive: realtimeActive(), realtimeElsewhere: realtimeElsewhere(), hub: hub() });

  return (
    <div class="tab-panel-actions">
      {/* Market data delay notice (the gateway serves 15-minute delayed data);
          with the paid tier (#252), the plan's state, which opens its dialog. */}
      {/* A hub symbol: its tier (none while the first real-time session is made); polled, it opens the hub admin
          notice instead of the plan dialog (specs/hub-live-stream.md). */}
      <Show when={badge().label}>
      <Show
        when={hubPolled() || (paid && hub() === null)}
        fallback={
          <Tooltip text={badge().tip} side="bottom">
            <span class="data-delay-badge" classList={{ "is-realtime": badge().realtime }} data-qa-id="data-delay-badge">{badge().label}</span>
          </Tooltip>
        }
      >
        <Tooltip text={badge().tip} side="bottom">
          <button
            type="button"
            class="data-delay-badge is-button"
            classList={{ "is-realtime": badge().realtime }}
            data-qa-id="data-delay-badge"
            onClick={() => (hubPolled() ? showHubLiveNotice() : showPlanDialog())}
          >
            {badge().label}
          </button>
        </Tooltip>
      </Show>
      </Show>
      {/* Web version: where to get the desktop app (the desktop shows its window
          controls in this place). */}
      <Show when={WEB_BUILD}>
        <a
          class="get-desktop-app-button"
          data-qa-id="get-desktop-app-button"
          href={DESKTOP_DOWNLOAD_URL}
          target="_blank"
          rel="noopener"
          onClick={() => track("desktop_link_clicked")}
          // Middle click opens the link too.
          onAuxClick={(e) => { if (e.button === 1) track("desktop_link_clicked"); }}
        >
          Get the desktop app
        </a>
      </Show>
      {/* New window (Ctrl+N) — multi-window only, so hidden off-shell. */}
      <Show when={isTauri()}>
        <button
          type="button"
          class="action-button new-window-button"
          data-qa-id="new-window-button"
          title="New window"
          aria-label="New window"
          onClick={() => openNewWindow()}
        >
          <Icon name="tab-new-window" size={28} />
        </button>
      </Show>
      {/* A downloaded update swaps the main-menu button for the reference app's green
          "Update the app" button; it opens the same menu. */}
      <Show
        when={updateReady()}
        fallback={
          <button
            type="button"
            class={"action-button main-menu-button" + (anchor() ? " opened" : "")}
            data-qa-id="main-menu-button"
            title="Main menu"
            aria-label="Main menu"
            aria-haspopup="menu"
            onClick={toggleMenu}
          >
            <Icon name="main-menu-meatballs" size={28} />
          </button>
        }
      >
        <button
          type="button"
          class={"main-menu-button main-menu-update-app-button" + (anchor() ? " opened" : "")}
          data-qa-id="main-menu-update-app-button"
          aria-haspopup="menu"
          onClick={toggleMenu}
        >
          <span class="main-menu-update-app-text">Update the app</span>
          <Icon name="main-menu-meatballs" size={28} />
        </button>
      </Show>
      <Show when={anchor()}>
        {(a) => (
          <MainMenu
            anchor={a()}
            onClose={() => setAnchor(null)}
            reopenLabel={props.reopenLabel}
            themeSetting={props.themeSetting}
            onThemeChange={props.onThemeChange}
            onOpenLink={props.onOpenLink}
            onAction={(action) => {
              if (action === "app-settings") props.onOpenAppSettings();
              else if (action === "markets") openMarkets();
              else if (action === "new-tab") props.onNewTab();
              else props.onReopen();
            }}
          />
        )}
      </Show>
    </div>
  );
}
