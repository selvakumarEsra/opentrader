/*
 * The web build's feature switches (WEBB-DOC REQ-WEBB-019): each is one build switch, off in the web build
 * (`npm run build:web`) until its hub module serves it, and always on in the desktop app. Turning one on is setting
 * its variable to `1` at build time, without other code changes. The community has its own,
 * `VITE_COMMUNITY_ENABLED` (src/data/community/api.ts, REQ-HSI-010).
 */
const WEB = import.meta.env.MODE === "web";

/** Whether a web build switch is on: the desktop app has every feature. */
export const webFeature = (value: string | undefined, web = WEB): boolean => !web || value === "1";

/** Alerts (the header's Alert button, the Alerts tab and settings tab, every "Add alert" row, Alt + A, the chart's
 *  alert lines and the alert engine): `VITE_ALERTS_ENABLED=1`, with the hub's live stream (HUB-2). */
export const ALERTS_AVAILABLE = webFeature(import.meta.env.VITE_ALERTS_ENABLED as string | undefined);


// Account sync has its own switch now that the hub's sync module serves it: SYNC_AVAILABLE in
// src/data/cloud-sync/boot.ts (`VITE_HUB_SYNC=0` leaves it out), on in the web build too, through the server's /hub/.
