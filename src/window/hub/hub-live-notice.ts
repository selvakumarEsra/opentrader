/*
 * The notice that real-time Indian market data is granted by the hub admin (specs/hub-live-stream.md REQ-HLS-006).
 * It replaces upstream's live-data offer for hub users: no price, plan, date, checkout or sign-in, and no request
 * to upstream's accounts server. One action opens the hub portal's address in the system browser, plus Skip.
 *
 * Shown once, the first time a hub-signed-in user without `stream:rt` opens a chart on a hub symbol, and once more a
 * week later if the token still lacks it; never while the token has it. Clicking the badge while polled shows it
 * too (that does not count as a showing).
 */
import { openUrl } from "@tauri-apps/plugin-opener";
import { showConfirm } from "../../components/Dialogs";
import { getItem, setItem } from "../../data/kv";
import { hasScope, hubSession } from "../../data/hub/session";

const KEY = "hub.liveNotice";
const WEEK_MS = 7 * 24 * 3600 * 1000;

/** What the notice says: no price, plan or date (REQ-HLS-006.A2). */
export const NOTICE = {
  title: "Real-time Indian market data",
  text: "Real-time Indian market data is granted by your market data hub's admin. Ask them to turn it on for your account. Until then, Indian prices are read from the hub every few seconds.",
  mainText: "Open the hub portal",
  cancelText: "Skip",
};

/** When the notice was first shown (UNIX ms), and whether its reminder was. */
type Seen = { firstAt: number | null; reminded: boolean };

function seen(): Seen {
  try {
    const v = JSON.parse(getItem(KEY) ?? "null") as Partial<Seen> | null;
    return { firstAt: typeof v?.firstAt === "number" ? v.firstAt : null, reminded: v?.reminded === true };
  } catch {
    return { firstAt: null, reminded: false };
  }
}

/** Which showing is due: the first, the reminder a week after it, or none (never with `stream:rt`, never a third). */
export function noticeDue(s: Seen, now: number, streamRt: boolean): "first" | "reminder" | null {
  if (streamRt) return null;
  if (s.firstAt === null) return "first";
  if (!s.reminded && now - s.firstAt >= WEEK_MS) return "reminder";
  return null;
}

/** The hub portal's address: the hub's own (`<hub address>/`). */
export function portalUrl(): string | null {
  const a = hubSession().address?.replace(/\/+$/, "");
  return a ? `${a}/` : null;
}

/** Shows the notice. */
export function showHubLiveNotice(): void {
  const url = portalUrl();
  showConfirm({
    ...NOTICE,
    intent: "neutral",
    onConfirm: () => {
      if (url) void openUrl(url).catch(() => {});
    },
  });
}

/** A chart opened on a hub symbol: the notice, when its first showing or its reminder is due. */
export function maybeShowHubLiveNotice(now = Date.now()): void {
  if (!hubSession().signedIn) return;
  const s = seen();
  const due = noticeDue(s, now, hasScope("stream:rt"));
  if (!due) return;
  setItem(KEY, JSON.stringify(due === "first" ? { firstAt: now, reminded: false } : { ...s, reminded: true }));
  showHubLiveNotice();
}
