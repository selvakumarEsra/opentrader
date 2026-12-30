import { describe, expect, it } from "vitest";
import { hotkeyLabel, isPrimary, keyLabel, osFrom } from "../os";

const MAC_UA = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)";
const WIN_UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36 Edg/131.0";
const LINUX_UA = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko)";

/** REQ-OSUI-001: the platform comes from the webview: WKWebView, WebView2, WebKitGTK. */
function readsThePlatformFromTheWebview() {
  expect(osFrom(MAC_UA)).toBe("mac");
  expect(osFrom(WIN_UA)).toBe("windows");
  expect(osFrom(LINUX_UA)).toBe("linux");
  expect(osFrom("")).toBe("linux");
}

/** REQ-OSUI-002.A1, A2: symbols in Apple's order, no separator; words keep a space; ⌃ for the Control key. */
function writesShortcutsTheMacWay() {
  const mac = (t: string) => hotkeyLabel(t, "mac");
  expect(mac("Ctrl + S")).toBe("⌘S");
  expect(mac("Ctrl+U")).toBe("⌘U");
  expect(mac("Ctrl + Shift + T")).toBe("⇧⌘T");
  expect(mac("Ctrl + Alt + Q")).toBe("⌥⌘Q");
  expect(mac("Alt + A")).toBe("⌥A");
  expect(mac("Shift+↓")).toBe("⇧↓");
  expect(mac("Ctrl + ,")).toBe("⌘,");
  expect(mac("Ctrl + /")).toBe("⌘/");
  expect(mac("Ctrl + +")).toBe("⌘+");
  expect(mac("Ctrl + Drag")).toBe("⌘ Drag");
  expect(mac("Ctrl + Double click")).toBe("⌘ Double click");
  expect(mac("Control + Tab")).toBe("⌃Tab");
  expect(mac("Control + Shift + Tab")).toBe("⌃⇧Tab");
  expect(mac("Ctrl")).toBe("⌘");
  expect(mac("Alt")).toBe("⌥");
  expect(mac("Esc")).toBe("⎋");
  expect(mac("F5")).toBe("F5");
  expect(keyLabel("Shift", "mac")).toBe("⇧");
  expect(keyLabel("Enter", "mac")).toBe("↩");
}

/** REQ-OSUI-002.A3: Windows and Linux read as before; the Control key is Ctrl. */
function keepsCtrlOnWindowsAndLinux() {
  for (const os of ["windows", "linux"] as const) {
    expect(hotkeyLabel("Ctrl + S", os)).toBe("Ctrl + S");
    expect(hotkeyLabel("Ctrl+Shift+T", os)).toBe("Ctrl+Shift+T");
    expect(hotkeyLabel("Control + Tab", os)).toBe("Ctrl + Tab");
    expect(keyLabel("Control", os)).toBe("Ctrl");
    expect(keyLabel("Alt", os)).toBe("Alt");
  }
}

/** REQ-OSUI-003: ⌘ on a Mac, Ctrl elsewhere; the other key alone is not it. */
function thePrimaryKeyIsCommandOnAMac() {
  const cmd = { ctrlKey: false, metaKey: true };
  const ctrl = { ctrlKey: true, metaKey: false };
  expect(isPrimary(cmd, "mac")).toBe(true);
  expect(isPrimary(ctrl, "mac")).toBe(false);
  expect(isPrimary(ctrl, "windows")).toBe(true);
  expect(isPrimary(cmd, "windows")).toBe(false);
  expect(isPrimary(ctrl, "linux")).toBe(true);
  expect(isPrimary({ ctrlKey: true, metaKey: true }, "mac")).toBe(false);
}

describe("the platform's way (REQ-OSUI)", () => {
  it("reads the platform from the webview (REQ-OSUI-001)", readsThePlatformFromTheWebview);
  it("writes shortcuts the Mac way (REQ-OSUI-002.A1, A2)", writesShortcutsTheMacWay);
  it("keeps Ctrl on Windows and Linux (REQ-OSUI-002.A3)", keepsCtrlOnWindowsAndLinux);
  it("takes ⌘ as the command key on a Mac (REQ-OSUI-003)", thePrimaryKeyIsCommandOnAMac);
});
