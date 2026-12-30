---
id: OSUI-DOC
title: A desktop app at home on macOS, Windows and Linux
owner: selvakumarEsra
priority: high
---

<!-- id: OSUI-DOC -->
# A desktop app at home on macOS, Windows and Linux

OpenTrader's window, shortcuts and type looked like a Windows app on every computer: minimize / maximize / close
buttons at the top right, shortcut hints reading `Ctrl + S`, a few shortcuts that answered only the Ctrl key (on a
Mac, Ctrl-click is a right click and ⌘ is the command key), and a Windows-leaning font. The app now follows the
computer it runs on: the window's controls, the shortcut keys and how they are written, the macOS menu bar and the
interface font are each the platform's own. The web build follows the visitor's computer the same way, except for the
window and the menu bar, which belong to the browser.

The platform is read once at start from the webview (macOS, Windows, or Linux for any other) and set on the page as
`data-os` (`mac`, `windows`, `linux`) for the styles.

Non-goals: per-platform layouts or icons beyond the title bar; translating key names other than the modifiers and
`Enter`/`Backspace`/`Delete`/`Esc`; changing which shortcuts exist; a Linux menu bar or tray.

<!-- id: REQ-OSUI-001 -->
## The window's title-bar controls MUST be the platform's own

macOS: the system's close / minimize / zoom buttons (traffic lights) sit at the top left over the tab strip, which
leaves them room and stays draggable; in full screen they hide and the room goes with them. Windows: minimize /
maximize-restore / close at the top right, close turning red on hover (as before). Linux: the same three at the top
right, drawn as round buttons in the style of GNOME and KDE (no red close). Double-clicking the strip's empty part
maximizes or restores on every platform.

implementations:
  - src/window/shell/WindowControls.tsx:WindowControls
  - src/lib/os.ts:currentOs
  - src-tauri/tauri.macos.conf.json

verifies:
  - src/lib/__tests__/os.test.ts:readsThePlatformFromTheWebview

## Acceptance
<!-- id: REQ-OSUI-001.A1 -->
- On macOS the window shows the system traffic lights at the top left and no buttons at the top right; the first tab starts to their right.
<!-- id: REQ-OSUI-001.A2 -->
- On macOS in full screen the traffic lights are hidden and the first tab starts at the left edge.
<!-- id: REQ-OSUI-001.A3 -->
- On Windows the window shows minimize / maximize / close at the top right, close red on hover.
<!-- id: REQ-OSUI-001.A4 -->
- On Linux the window shows round minimize / maximize / close buttons at the top right, none of them red.

<!-- id: REQ-OSUI-002 -->
## Shortcut hints MUST be written the platform's way

Everywhere the app shows a shortcut (menus, context menus, tooltips, the Keyboard shortcuts panel, hints in text),
macOS writes the modifiers as symbols with no separator, in Apple's order (⌃ ⌥ ⇧ ⌘): the app's command key `Ctrl`
as ⌘, `Alt` as ⌥, `Shift` as ⇧, a key that is the physical Control key (tab cycling) as ⌃, `Enter` as ↩,
`Backspace` as ⌫, `Delete` as ⌦, `Esc` as ⎋. Windows and Linux write `Ctrl + S`, `Alt + A`, as before. A hint
with words in it (`Ctrl + Drag`, `Ctrl + Double click`) keeps the words and changes only the keys.

implementations:
  - src/lib/os.ts:hotkeyLabel
  - src/lib/os.ts:keyLabel
  - src/components/Tooltip.tsx:Tooltip
  - src/window/shell/KeyboardShortcutsPanel.tsx:Keys

verifies:
  - src/lib/__tests__/os.test.ts:writesShortcutsTheMacWay
  - src/lib/__tests__/os.test.ts:keepsCtrlOnWindowsAndLinux

## Acceptance
<!-- id: REQ-OSUI-002.A1 -->
- On macOS `Ctrl + S` is shown as `⌘S`, `Ctrl + Shift + T` as `⇧⌘T`, `Ctrl + Alt + Q` as `⌥⌘Q`, `Alt + A` as `⌥A`, `Ctrl + Drag` as `⌘ Drag`.
<!-- id: REQ-OSUI-002.A2 -->
- On macOS next-tab is shown as `⌃Tab` (the Control key), not `⌘Tab`.
<!-- id: REQ-OSUI-002.A3 -->
- On Windows and Linux every hint reads as before (`Ctrl + S`).

<!-- id: REQ-OSUI-003 -->
## A shortcut MUST answer the platform's command key

On macOS every shortcut the app writes with `Ctrl` answers ⌘ (⌘1–⌘9 tabs, ⌘T, ⌘W, ⌘, settings, ⌘/ shortcuts,
⌘= / ⌘- / ⌘0 zoom, ⌥⌘Q reset time scale, ⌥⌘S / ⇧⌘S snapshot, ⌥⌘H hide drawings, ⌘-drag, ⌘-double-click), and
⌘Q quits as Exit does. Tab cycling stays on the Control key (⌃Tab, ⌃⇧Tab, ⌃PageUp/Down), as in every Mac
browser. On Windows and Linux the shortcuts answer Ctrl as before. Pressing the other platform's key (Ctrl+S on a Mac)
does nothing new: shortcuts that answered both keys before still do.

implementations:
  - src/lib/os.ts:isPrimary
  - src/window/shell/keyboard-shortcuts.ts:installKeyboardShortcuts
  - src/window/drawings/DrawingToolbar.tsx:DrawingToolbar

verifies:
  - src/lib/__tests__/os.test.ts:thePrimaryKeyIsCommandOnAMac

## Acceptance
<!-- id: REQ-OSUI-003.A1 -->
- On macOS ⌘2 activates the second tab, ⌘T opens a tab, ⌘= zooms the app in; ⌃2 does nothing.
<!-- id: REQ-OSUI-003.A2 -->
- On macOS ⌃Tab activates the next tab.
<!-- id: REQ-OSUI-003.A3 -->
- On Windows Ctrl+2 activates the second tab and ⌘/Win+2 does nothing, as before.

<!-- id: REQ-OSUI-004 -->
## The macOS app MUST have the standard menu bar

On macOS the menu bar shows OpenTrader (About OpenTrader, Settings… ⌘,, Services, Hide OpenTrader ⌘H, Hide Others
⌥⌘H, Show All, Quit OpenTrader ⌘Q), Edit (Undo, Redo, Cut, Copy, Paste, Select All, for text fields) and Window
(Minimize ⌘M, Zoom, Enter Full Screen). Settings… opens Settings; Quit saves every window first, as Exit does. A key
the page handles (⌘Z on a chart, ⌘W closing a tab) stays the page's; the Edit items act on text fields. Windows and
Linux keep no menu bar.

implementations:
  - src-tauri/src/app_menu.rs:mac_menu

## Acceptance
<!-- id: REQ-OSUI-004.A1 -->
- On macOS, OpenTrader > Quit OpenTrader (or ⌘Q) saves the windows and quits; Settings… (or ⌘,) opens Settings.
<!-- id: REQ-OSUI-004.A2 -->
- On macOS ⌘C / ⌘V copy and paste in a text field; ⌘Z on a chart still undoes the last drawing change.
<!-- id: REQ-OSUI-004.A3 -->
- The menu has no Close Window item: ⌘W closes the active tab, never the window.

<!-- id: REQ-OSUI-005 -->
## The interface MUST use the platform's system font

The interface font is the platform's: San Francisco on macOS, Segoe UI on Windows, the desktop's UI font on Linux
(its system font, else Ubuntu, Cantarell, Noto Sans or DejaVu Sans, whichever is installed). Monospace text keeps the
bundled JetBrains Mono. The thin scrollbars stay the same on every platform.

implementations:
  - src/styles.css
  - src/styles/fonts.css

## Acceptance
<!-- id: REQ-OSUI-005.A1 -->
- On Windows the interface text is Segoe UI; on macOS it is the system font; on Ubuntu it is Ubuntu.
