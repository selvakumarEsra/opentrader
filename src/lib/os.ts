/*
 * The computer the app runs on, and its way with shortcuts (specs/os-native-ui.md):
 *  - `currentOs`: macOS, Windows, or Linux for any other, read once from the webview (REQ-OSUI-001).
 *  - `hotkeyLabel` / `keyLabel`: a shortcut written in the app's neutral form (`Ctrl + S`, `Alt + A`) as the
 *    platform writes it: `⌘S`, `⌥A` on macOS, unchanged elsewhere (REQ-OSUI-002). `Ctrl` is the app's command key
 *    (⌘ on a Mac); `Control` is the physical Control key, the same everywhere (⌃ on a Mac, `Ctrl` elsewhere).
 *  - `isPrimary`: the command key of a key or mouse event: ⌘ on macOS, Ctrl elsewhere (REQ-OSUI-003).
 */
export type Os = "mac" | "windows" | "linux";

/** The platform named by a user agent. */
export function osFrom(userAgent: string): Os {
  if (/Mac|iPhone|iPad/i.test(userAgent)) return "mac";
  if (/Windows|Win32|Win64/i.test(userAgent)) return "windows";
  return "linux";
}

let current: Os | null = null;

/** This computer's platform. */
export function currentOs(): Os {
  if (!current) current = osFrom(typeof navigator === "undefined" ? "" : navigator.userAgent);
  return current;
}

/** Tests: act as another platform (null: read it again). */
export function setOsForTest(os: Os | null): void {
  current = os;
}

/** The modifier keys, in Apple's order, with their macOS symbols. */
const MAC_MODIFIERS: Record<string, { sym: string; order: number }> = {
  control: { sym: "⌃", order: 0 },
  alt: { sym: "⌥", order: 1 },
  option: { sym: "⌥", order: 1 },
  shift: { sym: "⇧", order: 2 },
  ctrl: { sym: "⌘", order: 3 },
  cmd: { sym: "⌘", order: 3 },
  meta: { sym: "⌘", order: 3 },
};

const MAC_KEYS: Record<string, string> = { enter: "↩", return: "↩", backspace: "⌫", delete: "⌦", del: "⌦", esc: "⎋", escape: "⎋" };

/** Key names written right after the modifiers on macOS (`⌃Tab`); other words get a space (`⌘ Drag`). */
const NAMED_KEY = /^(Tab|Space|PageUp|PageDown|Page Up|Page Down|Home|End|Insert|F\d{1,2}|[↩⌫⌦⎋])$/;

/** One key as the platform writes it. */
export function keyLabel(key: string, os: Os = currentOs()): string {
  const k = key.trim();
  if (os !== "mac") return /^control$/i.test(k) ? "Ctrl" : k;
  const lower = k.toLowerCase();
  return MAC_MODIFIERS[lower]?.sym ?? MAC_KEYS[lower] ?? k;
}

/** The keys of a shortcut written `Ctrl + S` or `Ctrl+S` (a last `+` is the plus key). */
export function hotkeyKeys(text: string): string[] {
  const parts = text.split(/\s*\+\s*/);
  if (parts.length > 1 && parts[parts.length - 1] === "" && text.trim().endsWith("+")) {
    parts.pop();
    if (parts[parts.length - 1] === "") parts.pop();
    parts.push("+");
  }
  return parts.map((p) => p.trim()).filter(Boolean);
}

/** A shortcut as the platform writes it: `⇧⌘T` on macOS for `Ctrl + Shift + T`; elsewhere as given. */
export function hotkeyLabel(text: string, os: Os = currentOs()): string {
  if (!text) return text;
  if (os !== "mac") return text.replace(/\bControl\b/g, "Ctrl");
  const keys = hotkeyKeys(text);
  const mods = keys.filter((k) => MAC_MODIFIERS[k.toLowerCase()]);
  if (!mods.length && keys.length === 1) return keyLabel(keys[0], os);
  const rest = keys.filter((k) => !MAC_MODIFIERS[k.toLowerCase()]).map((k) => keyLabel(k, os));
  const head = [...new Set(mods.map((k) => MAC_MODIFIERS[k.toLowerCase()]))]
    .sort((a, b) => a.order - b.order)
    .map((m) => m.sym)
    .join("");
  const tail = rest
    .map((k, i) => (i === 0 && head && (k.length === 1 || NAMED_KEY.test(k)) ? k : (head || i > 0 ? " " : "") + k))
    .join("");
  return head + tail;
}

/** Each key of a shortcut as the platform writes it, macOS's modifiers first in Apple's order (for keys drawn one
 *  by one, as in the Keyboard shortcuts panel). */
export function platformKeys(keys: string[], os: Os = currentOs()): string[] {
  if (os !== "mac") return keys.map((k) => keyLabel(k, os));
  const order = (k: string) => MAC_MODIFIERS[k.trim().toLowerCase()]?.order ?? 9;
  return [...keys].sort((a, b) => order(a) - order(b)).map((k) => keyLabel(k, os));
}

/** The platform's command key is held, and not the other one: ⌘ on macOS, Ctrl elsewhere. */
export function isPrimary(e: { ctrlKey: boolean; metaKey: boolean }, os: Os = currentOs()): boolean {
  return os === "mac" ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
}

/** Mark the page with the platform (`<html data-os="mac">`) for the styles. */
export function markDocumentOs(): void {
  if (typeof document !== "undefined") document.documentElement.dataset.os = currentOs();
}
