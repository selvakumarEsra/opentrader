/*
 * WindowControls — the window's title-bar buttons, the platform's own (specs/os-native-ui.md REQ-OSUI-001). The
 * native title bar is merged into the tab strip:
 *  - macOS: the system's traffic lights sit at the strip's left (tauri.macos.conf.json, window-bridge.ts
 *    `windowFrame`); this draws nothing and marks full screen on the page (`<html data-fullscreen>`), where they hide
 *    and the strip takes their room back (styles/tabs.css).
 *  - Windows: minimize / maximize-restore / close at the strip's right edge, close red on hover.
 *  - Linux: the same three as round buttons (`data-os="linux"` in styles/tabs.css).
 *
 * Tauri-only: outside the shell (plain browser / verify harness) the native
 * chrome — if any — still applies, so we render nothing and stay a no-op.
 */
import { createSignal, onCleanup, onMount, Show } from "solid-js";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isTauri } from "./window-bridge";
import { IconSvg } from "../../components/Icon";
import { currentOs } from "../../lib/os";

export function WindowControls() {
  if (!isTauri()) return null;

  const appWindow = getCurrentWindow();
  const mac = currentOs() === "mac";
  const [maximized, setMaximized] = createSignal(false);

  const sync = () => {
    if (mac) {
      appWindow
        .isFullscreen()
        .then((full) => {
          if (full) document.documentElement.dataset.fullscreen = "";
          else delete document.documentElement.dataset.fullscreen;
        })
        .catch(() => {});
      return;
    }
    appWindow.isMaximized().then(setMaximized).catch(() => {});
  };

  onMount(() => {
    void sync();
    // Track OS-driven size changes (snap, drag-to-edge, double-click, full screen) so the
    // maximize/restore glyph and the traffic lights' room stay correct.
    const unlisten = appWindow.onResized(() => void sync());
    onCleanup(() => void unlisten.then((f) => f()).catch(() => {}));
  });

  if (mac) return null;

  return (
    <div class="window-controls">
      <button
        class="window-control"
        aria-label="Minimize"
        title="Minimize"
        tabIndex={-1}
        onClick={() => void appWindow.minimize()}
      >
        <IconSvg name="ui-win-minimize-10" />
      </button>
      <button
        class="window-control"
        aria-label={maximized() ? "Restore" : "Maximize"}
        title={maximized() ? "Restore" : "Maximize"}
        tabIndex={-1}
        onClick={() => void appWindow.toggleMaximize()}
      >
        <Show
          when={maximized()}
          fallback={
            <IconSvg name="ui-win-maximize-10" />
          }
        >
          {/* Restore — two offset squares. */}
          <IconSvg name="ui-win-restore-10" />
        </Show>
      </button>
      <button
        class="window-control window-control-close"
        aria-label="Close"
        tabIndex={-1}
        onClick={() => void appWindow.close()}
      >
        <IconSvg name="ui-win-close-10" />
      </button>
    </div>
  );
}
