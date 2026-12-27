---
id: ASYNC-DOC
title: Account sync through the market data hub
owner: "@selvakumar"
priority: medium
version: 2
depends_on: [HSI-DOC]
---

<!-- id: ASYNC-DOC -->
# Account sync through the market data hub

While the user is signed in to the hub (HSI-DOC), the app keeps the user's settings and work on the hub account. Every computer and browser signed in to that account then has the same ones. This is upstream's account sync, cherry-picked from these commits:
- `afc850d9`, `10a915c0` and `43790be7`.
- The account-sync hunks of `9385bdb9`, `d912cfab`, `34565633`, `07b99908` and `14898fd8`.

It talks to the hub's sync API (market-data-hub `specs/account-sync.md`, SYNC-DOC) instead of upstream's Cloudflare Worker. The wire shapes are the same, so upstream's client code (`src/data/cloud-sync/`) is taken as it is. Only its base address, token and revision signal change.

A synced key is one saved value of the app (`ot:…`). The app keeps, per account:
- the revision it has read up to;
- the account copy's epoch;
- for each key, a fingerprint of the account's value it last had (the **base**).

A key whose saved value no longer matches its base was changed here, and is sent. A key the account changed is put in place if it was not changed here. If it was, the two values are combined.

Non-goals: syncing what belongs to one computer, namely the windows and their tabs, floating toolbar places, sign-in tokens, webhook addresses, imported files, plugins, a data plugin's watchlists, and the download folder. Also out of scope: a history of the account's copy, sharing between accounts, and sync without hub sign-in.

Test plan: upstream's vitest suites `src/data/cloud-sync/__tests__/*` and the layout tests of `14898fd8`/`07b99908`/`34565633`, run against a fake transport. An e2e run against a hub test instance covers two app instances and an account switch.

<!-- id: REQ-ASYNC-001 -->
## Sync MUST run only against the hub, signed in with a `sync:rw` token

The app's account base address is the hub's app API base `<hub>/app/v1`, so sync calls `<hub>/app/v1/sync` (SYNC-DOC REQ-SYNC-001). The fork sets this base for the sync client on its own; it is not `VITE_COMMUNITY_URL`, which points at `<hub>/community` (REQ-HSI-010). The token is the hub sign-in's token (HSI-DOC). In the web build the page holds no hub token: it calls sync through the fork's web server, which attaches the user's token (REQ-HSI-009). Sync is off when:
- no hub sign-in exists;
- the token lacks `sync:rw`;
- the signed-in user has no id;
- the user turned sync off in Settings > Sync.

In the web build, sync is off until the hub's sync module is live, through the feature switch of upstream `5ab3a3a5`.

implementations:
  - src/data/cloud-sync/hub.ts:hubTransport
  - src-tauri/src/hub_sync.rs:hub_sync_call
  - src/data/cloud-sync/index.ts:reconcile
  - src/data/cloud-sync/boot.ts:accountOf
  - src-tauri/crates/server/src/hub_auth.rs:proxy

verifies:
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:calls <hub>/app/v1/sync with the hub sign-in's token, and nothing of the community
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:makes no request while signed out, and says so
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:stops on NOT_ENTITLED and tries again only after the next sign-in
  - src/data/cloud-sync/__tests__/hub-sync-web.test.ts:calls the hub's sync through the web server, with no token of its own
  - src-tauri/src/hub_sync.rs:only_the_sync_routes
  - src-tauri/crates/server/src/hub_auth.rs:account_sync_goes_through_the_server
  - src/data/cloud-sync/__tests__/real-hub.test.ts:syncs two computers of one account, combines a change made on both, refuses no-sync tokens and stops when the copy is deleted

**Acceptance**
<!-- id: REQ-ASYNC-001.A1 -->
- When signed in to the hub, the desktop app's first sync request is `GET <hub>/app/v1/sync?since=…` with the hub token as a Bearer header. No request goes to `community.opentrader.markets` or to `<hub>/community`.
<!-- id: REQ-ASYNC-001.A2 -->
- When signed out, no sync request is made, and Settings > Sync shows the signed-out state.
<!-- id: REQ-ASYNC-001.A3 -->
- If the hub answers 403 `NOT_ENTITLED`, sync stops and Settings > Sync says the account has no sync access. No retry is made until the next sign-in.

<!-- id: REQ-ASYNC-002 -->
## The synced keys MUST be the user's settings and work, without what belongs to one computer

The synced set is upstream's `keys.ts` as of `43790be7`, plus `9385bdb9`:
- settings and preferences;
- drawing-tool modes, including the magnet and "Stay in drawing mode" toggles;
- recent symbols, chart and study defaults, templates and favourites;
- watchlists, flags and notes; screens; layouts; scripts; alerts; the journal and private ideas;
- alert sounds and trading preferences; hints already seen; the device registry;
- by prefix, `ot:drawings:`, `ot:oakscript:script:` and `ot:trading:table:`.

The fork's own saved keys, such as the hub address and the fundamentals view, are added to the set only when they hold no computer-specific value. The Market data hub token never syncs.

implementations:
  - src/data/cloud-sync/keys.ts:isSynced
  - src/data/cloud-sync/keys.ts:toCloud
  - src/data/cloud-sync/keys.ts:fromCloud
  - src/data/cloud-sync/keys.ts:appliesAtStart
  - src/data/kv.ts:applyFromSync

verifies:
  - src/data/cloud-sync/__tests__/keys.test.ts:has every saved key either synced or kept on its computer on purpose
  - src/data/cloud-sync/__tests__/engine.test.ts:never sends what belongs to the computer
  - src/data/cloud-sync/__tests__/engine.test.ts:keeps a plugin's lists, the shown list and list alerts on their computer
  - src/data/cloud-sync/__tests__/keys.test.ts:leaves the downloads folder and the hub address, this computer's, out of the app settings
  - src/data/cloud-sync/__tests__/keys.test.ts:puts a panel's size or view in place for the next start, a setting at once
  - src/data/__tests__/kv-sync-at-start.test.ts:is saved without its owner re-reading it; a setting is re-read at once

**Acceptance**
<!-- id: REQ-ASYNC-002.A1 -->
- Changing the theme, a watchlist, a drawing on `NSE:RELIANCE` or a script sends each key. Moving a floating toolbar or opening a new window sends nothing.
<!-- id: REQ-ASYNC-002.A2 -->
- The watchlists sent hold no data plugin's list, no shown-list id and no alert state. A received watchlist value keeps this computer's plugin lists and shown list.
<!-- id: REQ-ASYNC-002.A3 -->
- The app settings sent hold no `downloadFolder`. A received value keeps this computer's folder.
<!-- id: REQ-ASYNC-002.A4 -->
- A panel size received from the account while the app runs (such as `ot:rail:width`) is saved but not applied until the next start.

<!-- id: REQ-ASYNC-003 -->
## A computer's first sync with an account MUST NOT send anything before the user chooses

The first time a computer syncs with an account, it reads the account's whole copy and decides as follows:
- If the account is empty, this computer's keys are sent.
- If this computer has nothing the account lacks, or was just installed, the two are combined with no question.
- Otherwise the user chooses: **combine** both, **take the account's**, **keep this computer's**, or **don't sync**. Every window reloads after the account's values are put in place.

implementations:
  - src/data/cloud-sync/engine.ts:firstSync
  - src/data/cloud-sync/engine.ts:compareWithCloud
  - src/data/cloud-sync/index.ts:finishFirstSync
  - src/data/cloud-sync/index.ts:plainFirstSync
  - src/window/shell/cloud-sync-prompts.tsx:installCloudSyncPrompts

verifies:
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:asks before a first sync with an account that holds something else, and sends nothing before the answer
  - src/data/cloud-sync/__tests__/engine.test.ts:offers the three ways of a first sync

**Acceptance**
<!-- id: REQ-ASYNC-003.A1 -->
- A computer with its own watchlist, signing in to an account that has another, asks the question. No write request is made before the answer.
<!-- id: REQ-ASYNC-003.A2 -->
- "Take the account's" removes the synced keys that only this computer had. "Keep this computer's" sends its values in place of the account's.
<!-- id: REQ-ASYNC-003.A3 -->
- "Don't sync" turns sync off on this computer. Turning it on again asks again.

<!-- id: REQ-ASYNC-004 -->
## Changes MUST be sent a few seconds after they are made, in batches the hub accepts

A change is sent 3 s after the last change, and never later than 15 s after the first unsent change. A send carries at most 200 keys and about 6 000 000 characters of JSON. A value above 2 000 000 UTF-8 bytes is not sent. It is listed in Settings > Sync as too large to sync. Each send carries the revision read up to and the epoch.

implementations:
  - src/data/cloud-sync/index.ts:changed
  - src/data/cloud-sync/engine.ts:SyncEngine.push

verifies:
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:sends three changes made 1 s apart in one write, 3 s after the last
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:sends a drawing dragged for 30 s at least twice, the first within 15 s
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:sends 450 changed keys as writes of 200, 200 and 50
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:leaves a 3 MB drawing out, lists it, and sends the rest
  - src/data/cloud-sync/__tests__/engine.test.ts:counts a value's size in bytes, as the server does

**Acceptance**
<!-- id: REQ-ASYNC-004.A1 -->
- Three theme changes 1 s apart make one write, about 3 s after the last.
<!-- id: REQ-ASYNC-004.A2 -->
- A drawing dragged without pause for 30 s is sent at least twice, the first within 15 s of the drag's start.
<!-- id: REQ-ASYNC-004.A3 -->
- 450 changed keys go out as writes of 200, 200 and 50.
<!-- id: REQ-ASYNC-004.A4 -->
- A 3 MB drawing key is not sent. It appears in the Settings > Sync list of keys too large to sync, and the other keys of the batch are sent.

<!-- id: REQ-ASYNC-005 -->
## The account's changes MUST be read at start, on focus, and when its revision moves

The app reads the account's changes at these times:
- At start, before the app's modules read their saved values. It waits at most 1.5 s, and the rest arrives while the app runs.
- When the window that syncs gains focus.
- When the revision or epoch has moved. The app checks with `GET <base>/sync/state` once a minute, or with `/me/unread`'s `sync_rev`/`sync_epoch` when the hub's community module answers it (REQ-SYNC-010).

Reads continue page by page while the answer says `more`.

implementations:
  - src/data/cloud-sync/boot.ts:prepullCloudSync
  - src/data/cloud-sync/index.ts:checkAccount
  - src/data/cloud-sync/index.ts:onAccountRevision
  - src/data/cloud-sync/engine.ts:SyncEngine.pull

verifies:
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:reads another computer's change within a minute, and at once on focus
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:opens with the account's changes when the hub answers within 1.5 s, and on time when it does not
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:reads page after page while the answer says more, saving the revision after each

**Acceptance**
<!-- id: REQ-ASYNC-005.A1 -->
- A watchlist changed on computer B appears on computer A within 75 s with no user action, and at once when A's window is focused.
<!-- id: REQ-ASYNC-005.A2 -->
- At start, a reply from the hub within 1.5 s opens the app with the account's changes. A slower or failed read opens the app on time with the saved values, and the changes arrive later.
<!-- id: REQ-ASYNC-005.A3 -->
- An answer with `more: true` is followed by a read from its `rev` until `more` is false, and the read-up-to revision is saved after each page.

<!-- id: REQ-ASYNC-006 -->
## A key changed both here and on another computer MUST be combined, not overwritten

When a key received from the account was also changed here since its base, the app combines the two values and sends the result:
- Lists of items with an id keep the account's items and add this computer's others.
- Records combine field by field.
- Watchlists add this computer's symbols to the same list.

A removal on the account keeps this computer's changed value. When a write is refused as `behind` (409 with `behind: true`, REQ-SYNC-005), the app reads, combines and sends again, up to 3 times per cycle.

implementations:
  - src/data/cloud-sync/engine.ts:SyncEngine.sync
  - src/data/cloud-sync/keys.ts:combine
  - src/data/cloud-sync/keys.ts:combineRaw

verifies:
  - src/data/cloud-sync/__tests__/engine.test.ts:combines a change made on both computers before they synced
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:reads, combines and sends again when the write is refused as behind
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:follows a 409 behind refusal with a read and a write that succeeds
  - src/data/cloud-sync/__tests__/engine.test.ts:keeps a change made after its own write was read back
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:shows an error after 3 refused attempts, and sends the keys at the next cycle

**Acceptance**
<!-- id: REQ-ASYNC-006.A1 -->
- Computer A adds `NSE:TCS` and computer B adds `NSE:INFY` to the same watchlist while offline. After both sync, both computers show both symbols.
<!-- id: REQ-ASYNC-006.A2 -->
- A write refused as `behind` is followed by a read and a second write that succeeds. Neither computer's change is lost.
<!-- id: REQ-ASYNC-006.A3 -->
- This computer's own write, read back later, does not restore a value it has removed since.
<!-- id: REQ-ASYNC-006.A4 -->
- After 3 refused attempts in one cycle, Settings > Sync shows an error. The unsent keys stay marked as changed for the next cycle.

<!-- id: REQ-ASYNC-007 -->
## Changes made in any window MUST reach the account through the one window that syncs

One window syncs:
- In the desktop app, the main window. Embeds and tool windows never sync.
- In the web build, the browser tab holding the sync lock. Another tab takes the lock when that tab closes.

Values saved in any window reach the syncing window. Values put in place by sync reach the other windows like any saved change.

implementations:
  - src/data/cloud-sync/boot.ts:isSyncWindow
  - src/data/cloud-sync/boot.ts:holdSyncTab
  - src/data/cloud-sync/boot.ts:waitSyncTab
  - src/data/kv.ts:onWrite
  - src/data/kv.ts:followOtherTabs

verifies:
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:syncs from the main window only: another window makes no request
  - src/data/cloud-sync/__tests__/hub-sync-web.test.ts:is the tab holding the lock; another takes over when it closes
  - src/data/__tests__/kv-windows.test.ts:takes every change of another window, even while its own newer one is on its way
  - src/window/shell/__tests__/saved-layout-other-tab.test.ts:a layout an earlier version saved (or the account sync brought) from a tab this window has not opens whole

**Acceptance**
<!-- id: REQ-ASYNC-007.A1 -->
- In the desktop app, a script saved in a second window is sent by the main window. The second window makes no sync request.
<!-- id: REQ-ASYNC-007.A2 -->
- In the web build, with two tabs open, only one makes sync requests. Closing it makes the other start syncing within 5 s.
<!-- id: REQ-ASYNC-007.A3 -->
- A layout received from the account shows in every open window without a reload.

<!-- id: REQ-ASYNC-008 -->
## Changes made offline or during a failed send MUST be sent later, not lost

A failed send leaves its keys marked as changed. At start, the app compares every synced key with its base, so changes made while it was closed, offline, or signed out of the same account are found and sent. No separate queue is kept: the saved values and the bases are the queue.

implementations:
  - src/data/cloud-sync/engine.ts:SyncEngine.push
  - src/data/cloud-sync/index.ts:refused

verifies:
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:keeps changes made with the hub out of reach, says so, and sends them at the next cycle
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:sends at the next start a change made just before quitting
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:shows a 503 as an error and sends the same keys at the next cycle
  - src/data/cloud-sync/__tests__/engine.test.ts:keeps what was not sent for the next time

**Acceptance**
<!-- id: REQ-ASYNC-008.A1 -->
- Changing three keys with the network off, then reconnecting, sends the three keys at the next cycle.
<!-- id: REQ-ASYNC-008.A2 -->
- Changing a key and quitting before the 3 s delay sends it at the next start.
<!-- id: REQ-ASYNC-008.A3 -->
- A write answered 503 `UNAVAILABLE` or 500 sets Settings > Sync to an error state. The next cycle, at most a minute later, sends the same keys.

<!-- id: REQ-ASYNC-009 -->
## A layout saved elsewhere MUST be taken when this tab is untouched, and asked about when it is not

Two cases apply to a tab showing a saved layout whose saved copy changed on another computer or in another window:
- **The tab was not changed since they were last in step.** It takes the newer save, also after a restart, with Autosave off, and in tabs not shown. It adds no undo step back to the older charts and writes nothing back. While the user draws, drags, replays, or has a dialog open, it waits until they are done.
- **The tab was changed too.** Autosave does not save over the newer layout. The app asks once which one to keep, and saves nothing until the user answers or saves the layout by hand.

This follows upstream `14898fd8` and `07b99908`.

implementations:
  - src/window/shell/saved-layouts.ts:createSavedLayouts
  - src/window/shell/layout-step.ts:layoutAction
  - src/window/shell/user-busy.ts:userBusy

verifies:
  - src/window/shell/__tests__/layout-autosave-elsewhere.test.ts:is taken when nothing was changed here, and nothing is written back
  - src/window/shell/__tests__/layout-autosave-elsewhere.test.ts:asks once when the chart was changed here too; cancelled, neither is touched until a save by hand
  - src/window/shell/__tests__/layout-autosave-elsewhere.test.ts:keeps the chart or takes the newer layout, as answered
  - src/window/shell/__tests__/layout-autosave-elsewhere.test.ts:waits for the end of what the user is doing

**Acceptance**
<!-- id: REQ-ASYNC-009.A1 -->
- Computer B saves layout "Swing" while computer A shows it untouched. A's tab shows B's charts within the read interval, and A's undo has no step back to the older charts.
<!-- id: REQ-ASYNC-009.A2 -->
- A has an unsaved edit to "Swing" when B's save arrives. A asks which to keep and does not autosave meanwhile. Choosing B's discards A's edit, and choosing A's saves it over B's.
<!-- id: REQ-ASYNC-009.A3 -->
- A newer save arriving while the user drags a drawing waits until the drag ends.

<!-- id: REQ-ASYNC-010 -->
## A saved layout opened in another tab MUST show its synced drawings

A layout opened in a tab other than the one that saved it gets its "Sync in layout" drawings in the tab that opens it. Its charts take new ids when another tab already uses theirs. Re-assigned ids do not count as a change to the layout. This follows upstream `34565633`.

implementations:
  - src/window/shell/saved-layouts.ts:createSavedLayouts

verifies:
  - src/window/shell/__tests__/saved-layout-other-tab.test.ts:shows the layout's 'Sync in layout' drawings on the tab that opened it
  - src/window/shell/__tests__/saved-layout-other-tab.test.ts:each tab keeps the drawings of its own charts
  - src/window/shell/__tests__/saved-layout-other-tab.test.ts:saved from the second tab, it still reads as saved in the first and keeps the key format other versions read

**Acceptance**
<!-- id: REQ-ASYNC-010.A1 -->
- Layout "Swing", synced from another computer with two drawings, opened in a new tab shows both drawings. The next save keeps both.
<!-- id: REQ-ASYNC-010.A2 -->
- Opening the layout in a second tab while the first still shows it leaves the first tab's drawings unchanged, and marks neither tab as changed.
<!-- id: REQ-ASYNC-010.A3 -->
- A drawing not marked "Sync in layout" is not carried into the tab that opens the layout, and opening the layout sends no sync write.

<!-- id: REQ-ASYNC-011 -->
## Signing out or switching accounts MUST NOT mix two accounts' synced state

The sync state records the account it belongs to and a fingerprint of the sign-in session. The rules:
- **Signing out:** sync stops.
- **Signing in to another account:** the old state is forgotten before anything of the new account is read, and the first-sync question is asked (REQ-ASYNC-003).
- **Reading at start:** this happens only when the saved token is the one the state was made with.
- **Web build:** a browser's storage is shared by whoever signs in to it. So, after the user confirms, signing out removes the synced data stored in the browser (the synced keys and the sync state). They stay on the account (owner decision, 26/12/2026).

implementations:
  - src/data/cloud-sync/boot.ts:sessionMark
  - src/data/cloud-sync/index.ts:reconcile
  - src/data/cloud-sync/index.ts:signOutOfHub
  - src/window/shell/hub-sign-out.ts:signOutFromHub

verifies:
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:signing in to another account sends nothing of the first before the second's answer, and asks
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:reads nothing at start with another account's state, and drops it once the session is known
  - src/data/cloud-sync/__tests__/hub-sync-web.test.ts:removes the synced data from the browser on sign-out only once the user confirmed

**Acceptance**
<!-- id: REQ-ASYNC-011.A1 -->
- Signing out of A and into B on the same computer sends nothing of A's to B before B's first-sync answer, and asks B's first-sync question.
<!-- id: REQ-ASYNC-011.A2 -->
- If the app starts with a token of B and a sync state of A, nothing is read at start, and A's state is dropped once B's session is known.
<!-- id: REQ-ASYNC-011.A3 -->
- In the web build, after A signs out (confirmed), the browser holds no `ot:` key of the synced set. B signing in next sees only B's account values.
<!-- id: REQ-ASYNC-011.A4 -->
- In the web build, cancelling the sign-out confirmation leaves the user signed in and removes no key; no synced key is removed from the browser without the confirmation.

<!-- id: REQ-ASYNC-012 -->
## Deleting the account's copy MUST stop sync on every computer

Settings > Sync can delete the account's copy (`DELETE <base>/sync`). Sync then turns off on this computer. Another computer stops when it sees the new epoch, either in a read or state answer, or in a 409 write refusal without `behind`. It forgets its sync state and tells the user.

implementations:
  - src/data/cloud-sync/index.ts:deleteAccountCopy
  - src/data/cloud-sync/index.ts:stopWiped
  - src/data/cloud-sync/hub.ts:hubTransport

verifies:
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:stops when another computer deleted the account's copy, tells the user, and keeps the values
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:deletes the account's copy with DELETE <hub>/app/v1/sync and turns sync off here
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:stops on a 409 with only the new epoch, and does not try again
  - src/data/cloud-sync/__tests__/engine.test.ts:stops when the account's copy was deleted

**Acceptance**
<!-- id: REQ-ASYNC-012.A1 -->
- After computer A deletes the account's copy, computer B's next state check shows a new epoch. B stops syncing, shows the "copy was deleted" notice, and keeps its own saved values.
<!-- id: REQ-ASYNC-012.A2 -->
- A write refused with 409 and `epoch` but no `behind` stops sync the same way and is not retried.

<!-- id: REQ-ASYNC-013 -->
## An alert MUST fire on the one computer that runs it

With sync on, each alert runs on the computer it was made on until the user moves it to another. The computers of the account are listed in the synced device registry (`ot:sync:devices`). Before an alert fires, the app reads the account, waiting at most 2 s, so an alert another computer took over does not fire on both. Alerts made before sync was turned on run on this computer.

implementations:
  - src/data/alert-store.ts:runsHere
  - src/data/cloud-sync/device.ts:readAccountBeforeFire
  - src/data/cloud-sync/device.ts:registerDevice

verifies:
  - src/data/cloud-sync/__tests__/alert-owner.test.ts:is checked only on the computer it runs on, and moved by Run on this computer
  - src/data/cloud-sync/__tests__/alert-owner.test.ts:reads the account before firing: a rule moved to another computer fires there only
  - src/data/cloud-sync/__tests__/device.test.ts:waits 2 seconds at most, and fires when the account cannot be read

**Acceptance**
<!-- id: REQ-ASYNC-013.A1 -->
- An alert made on computer A and synced to computer B fires on A only.
<!-- id: REQ-ASYNC-013.A2 -->
- An alert moved to B on B, just before its condition is met on A, fires on B and not on A.
<!-- id: REQ-ASYNC-013.A3 -->
- With the hub unreachable, the 2 s read times out and the alert fires where its last known owner is.
<!-- id: REQ-ASYNC-013.A4 -->
- An alert owned by computer B never fires on computer A, even when its condition is met on A and B is offline.

<!-- id: REQ-ASYNC-014 -->
## Hub refusals MUST be shown as a sync status the user can act on

Settings > Sync shows one of these states: off, signed out, starting, choosing, syncing, up to date (with the time), or error (with the hub's `error` message). The app reacts to hub answers as follows:
- **401:** the app asks the user to sign in again (HSI-DOC).
- **413 `TOO_LARGE` for a full account:** the app shows the hub's message and retries no faster than once a minute.
- **429 `RATE_LIMITED`:** the app waits for `Retry-After`.
- **503:** the app retries at the next cycle.

implementations:
  - src/data/cloud-sync/hub.ts:HubSyncError
  - src/data/cloud-sync/index.ts:refused
  - src/window/header/app-settings/SyncTab.tsx:SyncTab

verifies:
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:makes no write for the Retry-After of a 429, and shows the hub's message
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:stops on 401 with the sign-in prompt, and resumes from the saved revision after signing in again
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:keeps changes made with the hub out of reach, says so, and sends them at the next cycle
  - src/data/cloud-sync/__tests__/hub-sync.test.ts:waits a minute after a full account's 413
  - src-tauri/src/hub_sync.rs:the_answer_keeps_status_body_and_wait

**Acceptance**
<!-- id: REQ-ASYNC-014.A1 -->
- A 429 answer with `Retry-After: 3600` makes no sync write for the next 3 600 s, and Settings > Sync shows the hub's message.
<!-- id: REQ-ASYNC-014.A2 -->
- A 401 answer stops sync and shows the sign-in prompt. After signing in again to the same account, sync resumes from the saved revision without the first-sync question.
<!-- id: REQ-ASYNC-014.A3 -->
- With the network down, the status reads as an error saying the hub is unreachable, and the next cycle retries.
