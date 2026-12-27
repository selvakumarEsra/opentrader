---
id: COMC-DOC
title: The Community on the owner's market data hub
owner: "@selvakumar"
priority: medium
version: 3
depends_on: [HSI-DOC, COM-DOC]
---

<!-- id: COMC-DOC -->
# The Community on the owner's market data hub

The app's Community panel, the Community website and the posting script talk to upstream's Cloudflare Worker at
`community.opentrader.markets` today (`src/data/community/api.ts`). The fork also carries an older copy of that Worker
in `deploy/community`, with migrations `0001`–`0010`, which it never deploys. The owner's hub now serves the Community
(market-data-hub `specs/community.md`, COM-DOC) under `<hub origin>/community` (owner decision 27, 26/12/2026), with
the same wire contract
(`src/community-shared/contract.ts`). Members are the hub's admin-created users, signed in through the hub session
(HSI-DOC). Moderators are hub admins. Anonymous reads are off on the hub (owner decision 26), so every community
request, picture and file needs the member's access.

This document covers the client side:
- pointing the client at the hub;
- the hub session and the features the hub does not serve;
- ticker communities for the listings the app charts;
- retiring the Worker copy;
- the upstream Community commits the fork cherry-picks (assessment rows with `hub_workstream` "HUB-6 Community" and
  target `hub+fork`, plus `d8a5cf7a`, which is fork-only).

Each feature turns on when its hub phase is live (COM-DOC phases (a)–(d)). Until phase (a) is live, releases keep
`VITE_COMMUNITY_ENABLED=0` (REQ-HSI-010).

Non-goals:
- upstream's sign-in providers and e-mail codes, billing and the live-data pass, account sync (HUB-5), the contact
  form and administrators' e-mail alerts;
- the ChartArt BB+RSI strategy script of `89b09adb`, which can be taken separately as an app feature.

Test plan: vitest for the API client (base path, Bearer token, error text), the site router under the base path, the
ticker-community mapping, the private-idea store, the live room's join/leave/auth and the browser version's server
forwarding. One end-to-end run against a hub
community in `pgtest`: sign in, post, reply live, thumbs, bell, removal (evidence: unit, e2e).

**Notes from the implementation (26/12/2026).** Where this document and the hub's behaviour differ, the client follows the hub:
- The website signs in through the hub's `/login?next=<path under /community>` door: signed out, it goes to the portal's
  sign-in (and password change) and then loads the path in full; signed in, it goes straight there. A refused request
  or a room closed with 4401 shows the site's sign-in prompt, whose button takes that door.
- The website's live rooms are the hub's, opened on its own origin and signed in at the handshake by the portal's
  cookie: the page sends nothing. The app and the browser version's server send the token message; the server passes
  the hub's close code and reason on to the page, so a 4401 shows the sign-in prompt there too, without reconnecting.
- With the Community off, the desktop keeps its right-rail tab, named "Private ideas", for REQ-COMC-006.A5. The
  browser version shows no tab, as REQ-HSI-010.A1 says.
- `.github/workflows/web-image.yml` (WEBB-DOC) still runs `wrangler` for the web build. No workflow deploys a community
  Worker any more (REQ-COMC-008.A1).

<!-- id: REQ-COMC-001 -->
## The client MUST address the hub's community base and no upstream address

`VITE_COMMUNITY_URL` is the hub's community base, `<hub origin>/community`. Every API call, picture, backtest file and
live room is built from it. Because anonymous reads are off, the app fetches pictures and backtest files with the
member's token and shows them from memory, not through a plain address. The links that upstream fixes to `opentrader.markets` must not do so in the fork: the
panel's website link (`WEBSITE`), the website's app and download links, and the rules and terms pages. The website
link becomes the community base. The others become addresses that the fork's build sets, and a link whose address is
not set is not shown. A release with the Community enabled and no `VITE_COMMUNITY_URL` fails to build (REQ-HSI-010).

implementations:
  - src/data/community/api.ts:send
  - src/data/community/api.ts:request
  - src/data/community/api.ts:fetchImage
  - src/community-shared/AuthImage.tsx:AuthImage
  - src/community-shared/parts.tsx:SignInBox

verifies:
  - src/data/community/__tests__/community-off.test.ts:sends the feed and a picture to <hub>/community with the member's token
  - src/data/community/__tests__/community-off.test.ts:sends nothing without the member's token, and never to the hub origin's root
  - src/data/community/__tests__/community-off.test.ts:the website link is the community base
  - src/release/__tests__/upstream-hosts.test.ts:names no *.opentrader.markets host but api.opentrader.markets outside the gated spots

**Acceptance**
<!-- id: REQ-COMC-001.A1 -->
- With `VITE_COMMUNITY_URL=https://hub.example/community`, the panel's feed request goes to `https://hub.example/community/feed`, and a post's picture `/images/abc` loads from `https://hub.example/community/images/abc`.
<!-- id: REQ-COMC-001.A2 -->
- A search of the built app and site for `opentrader.markets` finds no address that the Community uses.
<!-- id: REQ-COMC-001.A3 -->
- The panel's "Open the website" link opens `https://hub.example/community`.
<!-- id: REQ-COMC-001.A4 -->
- No community request, picture or file load goes out without the member's token, and none is sent to the hub origin's root (`https://hub.example/feed`).

<!-- id: REQ-COMC-002 -->
## The Community MUST use the hub session for its member

The Community does not sign in on its own. It uses the HSI-DOC session: every request carries the session's access
token as Bearer (REQ-HSI-008), and the member is `GET /me` after sign-in. There is no provider choice. Sign in and
sign out go through the hub session, so the panel and Settings are always in the same state. If the session lacks
`community:rw`, the panel says that the hub admin must grant the Community. It does not offer sign-in again. A `401`
triggers HSI's refresh once before the member is treated as signed out.

In the browser version (WEBB-DOC), the server session is the only sign-in (owner decision 12). The page holds no hub
token: it sends its community calls, picture and file loads and live rooms to its own server under
`/api/community/…`, which forwards them to `<hub origin>/community/…` and attaches the user's token server-side. The
server refreshes that token, and a signed-out server session answers the page 401.

implementations:
  - src/data/community/session.ts:access
  - src/data/community/session.ts:refreshMe
  - src/data/community/session.ts:initSession
  - src/data/community/session.ts:signOut
  - src/data/community/api.ts:send
  - src-tauri/crates/server/src/community.rs:forward

verifies:
  - src/data/community/__tests__/community-off.test.ts:signed in with community:rw, the member is GET /me, with no second sign-in
  - src/data/community/__tests__/community-off.test.ts:a session without the Community is told to ask the hub admin, and asks the hub nothing
  - src/data/community/__tests__/community-off.test.ts:an expired token is refreshed once and the request repeated
  - src/data/community/__tests__/community-off.test.ts:a failed refresh shows the member as signed out, with the hub's message
  - src/data/community/__tests__/community-off.test.ts:signing out in the Community signs the app out of the hub
  - src/data/community/__tests__/community-off.test.ts:the browser version's page sends its calls to /api/community with no token
  - src-tauri/crates/server/src/community.rs:the_page_reaches_the_community_through_the_server

**Acceptance**
<!-- id: REQ-COMC-002.A1 -->
- Signed in through Settings with `community:rw`, the Community tab shows the member's name from `GET /me` without a second sign-in.
<!-- id: REQ-COMC-002.A2 -->
- With a session granted `rest:read` only, the tab shows "Ask your hub admin to grant the Community", and no Sign in button.
<!-- id: REQ-COMC-002.A3 -->
- An expired access token on a Community request is refreshed once and the request repeated. A failed refresh shows the member as signed out.
<!-- id: REQ-COMC-002.A4 -->
- Signing out in the Community tab signs the app out of the hub (REQ-HSI-007).
<!-- id: REQ-COMC-002.A5 -->
- In the browser version, the page's feed request goes to `/api/community/feed` on its own origin, carries no `Authorization` header, and reaches the hub's `/community/feed` with the user's token. Without a server session it answers 401 and the hub receives nothing.

<!-- id: REQ-COMC-003 -->
## Features the hub does not serve MUST be absent from the client

The client must not show the following, because COM-DOC does not serve them:
- upstream's provider buttons;
- the bot check before a first post;
- the account deletion button (hub accounts are deleted by an admin, REQ-PRT-018);
- the administrators' e-mail alerts form;
- the contact page and its messages list;
- appointing moderators.

No request goes to the routes behind them.

implementations:
  - src/data/community/api.ts:api
  - src/community-site/router.ts:parseRoute
  - src/window/right-rail/community/MoreViews.tsx

verifies:
  - src/data/community/__tests__/community-off.test.ts:has no account deletion, e-mail alerts, contact, bot check, providers or moderator appointment
  - src/data/community/__tests__/community-off.test.ts:a first post is sent straight to POST /communities/{id}/posts
  - src/community-site/__tests__/site.test.ts:has no contact page

**Acceptance**
<!-- id: REQ-COMC-003.A1 -->
- The Account view has no "Delete account" button and no e-mail alerts form, even for an admin.
<!-- id: REQ-COMC-003.A2 -->
- The website has no `/contact` page. `/contact` shows the site's "Page not found".
<!-- id: REQ-COMC-003.A3 -->
- Posting for the first time sends `POST /communities/{id}/posts` directly, with no `/check/start` before it.

<!-- id: REQ-COMC-004 -->
## The website MUST work under the hub's community base path

The site (`vite build --mode community`) is served by the hub under `/community` (REQ-COM-022). Its router reads paths
relative to that base. Every link it writes, including `postHref`, starts with the base. Its pictures and scripts load
from it. As in the browser version (owner decision 12), its pages hold no hub token: the site signs in through the
portal's own web sign-in on the hub origin, with a return page under the base, and its requests carry the portal's
session cookie, which the hub checks server-side (REQ-COM-002). Owner decision 26/12/2026: the site reuses the portal's
sign-in cookie; there is no separate community sign-in.

implementations:
  - src/community-site/router.ts:siteHref
  - src/community-site/router.ts:sitePath
  - src/community-site/router.ts:parseRoute
  - src/data/community/session.ts:portalSignInUrl
  - src/data/community/session.ts:signIn
  - src/community-site/main.tsx:Site
  - vite.config.ts

verifies:
  - src/community-site/__tests__/site.test.ts:reads a page's address without the base, and writes every link with it
  - src/community-site/__tests__/site.test.ts:goes to the portal's sign-in page, coming back to the page it was on
  - src/community-site/__tests__/site.test.ts:sends its calls with the cookie, and no Authorization header
  - src/community-site/__tests__/site.test.ts:a 403 answer means the account has no Community
  - src/community-site/__tests__/site.test.ts:the sign-in button sends the browser to the hub's /login with the page it was on
  - src/community-site/__tests__/site.test.ts:a 401 answer shows the sign-in prompt

**Acceptance**
<!-- id: REQ-COMC-004.A1 -->
- Opening `<hub>/community/t/NSE:RELIANCE` shows that ticker's page, and its post links start with `/community/t/NSE:RELIANCE/comments/`.
<!-- id: REQ-COMC-004.A2 -->
- Signing in on the website opens the portal's sign-in page and returns to a page under `/community`.
<!-- id: REQ-COMC-004.A3 -->
- A full reload of any site page under the base shows the same page.
<!-- id: REQ-COMC-004.A4 -->
- No site page stores a hub token in memory or browser storage, and no request it sends carries an `Authorization` header. Signed out, a ticker page shows the sign-in prompt and no posts.
<!-- id: REQ-COMC-004.A5 -->
- A visitor already signed in to the portal opens `<hub>/community` and sees their member name and can post without signing in again. When the portal session has ended, the next site request is refused and the site shows its sign-in prompt instead of an error page.

<!-- id: REQ-COMC-005 -->
## A charted listing MUST map to its ticker community

A chart symbol `EXCHANGE:SYMBOL` that the app charts, US listings included, maps to the community
`t:EXCHANGE:SYMBOL` in capitals, keeping a space as `_` (owner decision 29, 26/12/2026). For example, `NSE:RELIANCE`
maps to `t:NSE:RELIANCE` and `NASDAQ:AAPL` to `t:NASDAQ:AAPL`. The hub checks the ticker on first use (REQ-COM-007):
an Indian listing must be known to its Market API, and another exchange must be on its allow-list. A symbol without
an exchange maps to no public community and can hold only private ideas (REQ-COMC-006). This covers bare tickers,
imported series, formulas, economic series and a data plugin's own symbols. The site's ticker pages, the watchlist's
"my tickers" (`PUT /me/tickers`) and the post composer all use this mapping.

implementations:
  - src/data/community/api.ts:tickerCommunityId
  - src/data/community/api.ts:myTickers
  - src/window/right-rail/community/CommunityPanel.tsx:publicSymbol
  - src/agent/community-tools.ts

verifies:
  - src/data/community/__tests__/community-off.test.ts:maps EXCHANGE:SYMBOL to t:EXCHANGE:SYMBOL, and a symbol without an exchange to none
  - src/data/community/__tests__/community-off.test.ts:a watchlist's tickers are its listings with a community
  - src/data/community/__tests__/community-off.test.ts:shows the hub's message when it refuses a ticker
  - src/data/__tests__/trade-journal-share.test.ts:opens one trade as a post-mortem in its ticker, with the chart, and nothing written

**Acceptance**
<!-- id: REQ-COMC-005.A1 -->
- `NSE:RELIANCE`, `nse:nifty_50` and `NASDAQ:AAPL` map to `t:NSE:RELIANCE`, `t:NSE:NIFTY_50` and `t:NASDAQ:AAPL`. `AAPL` and a formula map to none.
<!-- id: REQ-COMC-005.A2 -->
- On a formula's chart, the composer offers only Private, and no community request is made for it. When the hub refuses `t:LSE:VOD` with 400, the composer shows the hub's message and offers Private.
<!-- id: REQ-COMC-005.A3 -->
- A watchlist holding `NSE:TCS`, `NASDAQ:AAPL` and `AAPL` sends `PUT /me/tickers` with `NSE:TCS` and `NASDAQ:AAPL` only.

<!-- id: REQ-COMC-006 -->
## Private ideas MUST stay on this computer and work without an account

Cherry-pick of `d8a5cf7a` (#436). The composer offers Public or Private. Private is the only choice when signed out,
and the default on a symbol without a community. A private idea is kept in the app's local storage on the chart's
symbol and never sent to the hub. It is settled by the shared idea rules (`src/community-shared/idea-rules.ts`) on
the symbol's daily bars, in its exchange's time zone. A rescaled series rescales its levels with it. "My private
ideas" lists them across symbols with their state and R. Private ideas keep working while the Community is switched
off (`VITE_COMMUNITY_ENABLED=0`), locally and without an account (owner decision 30, 26/12/2026).

implementations:
  - src/data/community/private-ideas.ts:createPrivateIdea
  - src/data/community/private-ideas.ts:settlePrivateIdeas
  - src/data/community/private-ideas.ts:updatePrivateIdea
  - src/window/right-rail/community/CommunityPanel.tsx:CommunityPanel

verifies:
  - src/data/community/__tests__/private-ideas.test.ts:is saved and listed again after a restart, with no request to the hub
  - src/data/community/__tests__/private-ideas.test.ts:settles on the symbol's own days and session close
  - src/data/community/__tests__/private-ideas.test.ts:changes the levels while pending only, starting again from now
  - src/data/community/__tests__/community-off.test.ts:does not read nor send a saved session token, and calls no server

**Acceptance**
<!-- id: REQ-COMC-006.A1 -->
- Signed out, a private long idea on `NSE:RELIANCE` is saved, and it is listed after a restart. No request reaches the hub.
<!-- id: REQ-COMC-006.A2 -->
- With daily bars whose close crosses the entry and then whose low reaches the stop, the idea shows `stopped` and -1 R. The last session is used only 30 minutes after its IST close.
<!-- id: REQ-COMC-006.A3 -->
- An idea's levels can be edited while it is `pending`, which restarts it from now. Once it is `open`, only its title and text can be edited.
<!-- id: REQ-COMC-006.A4 -->
- When the hub refuses a public idea, the composer offers to save it as a private one.
<!-- id: REQ-COMC-006.A5 -->
- In a build with `VITE_COMMUNITY_ENABLED=0`, the composer saves and lists a private idea, shows no Public choice, and makes no hub request.

<!-- id: REQ-COMC-007 -->
## Live replies MUST follow the post shown and join its room as the member

Cherry-pick of `cdc941ec`. When going from one post to another, the reader leaves the previous room before it closes,
so its replies never land in the new thread. Leaving the post closes its room. The first message on a room is
`{"type":"auth","token":"<access token>"}` (REQ-COM-019). In the browser version the page opens the room on its own
server (`/api/community/posts/{id}/live`), which sends that message with the user's token, so the page sends none. A
lost connection comes back after 2 s, doubling up to 60 s.
A reply that arrives both live and in the answer to the reader's own send is counted once.

implementations:
  - src/community-shared/post-thread.ts:createPostThread
  - src/data/community/api.ts:liveRoom
  - src-tauri/crates/server/src/community.rs:live
  - src-tauri/crates/server/src/community.rs:relay
  - src/data/community/api.ts:roomSignedOut

verifies:
  - src/community-shared/__tests__/post-thread.test.ts:the room's first message is the auth message with the access token
  - src/community-shared/__tests__/post-thread.test.ts:going from A to B closes A's room
  - src/community-shared/__tests__/post-thread.test.ts:the website's room sends nothing, and a 4401 close signs the reader out without coming back
  - src/community-site/__tests__/site.test.ts:opens the hub's room on its own origin and sends no token
  - src/community-shared/__tests__/post-thread.test.ts:a lost connection comes back to the post shown
  - src/data/community/__tests__/community-off.test.ts:the desktop's room is the hub's, signed in with the session's token
  - src/data/community/__tests__/community-off.test.ts:the browser version's room is on its own server, which signs in
  - src-tauri/crates/server/src/community.rs:the_live_room_is_signed_in_by_the_server
  - src-tauri/crates/server/src/community.rs:the_hubs_close_code_reaches_the_page
  - src/data/community/__tests__/community-off.test.ts:the browser version's room refused with 4401 signs the member out
  - src/community-shared/__tests__/replies.test.ts:counts once when the live update comes before the answer, and keeps the answer's copy

**Acceptance**
<!-- id: REQ-COMC-007.A1 -->
- Going from post A to post B, a reply posted to A afterwards does not appear in B's thread, and A's socket is closed.
<!-- id: REQ-COMC-007.A2 -->
- The room's first message is the auth message with the current access token.
<!-- id: REQ-COMC-007.A3 -->
- The reader's own reply, received both live and in the answer, raises the reply count by one.

<!-- id: REQ-COMC-008 -->
## The fork's copy of the community Worker MUST be retired

`deploy/community` is removed: the Worker's source, its D1 migrations `0001`–`0010`, its tests and its package. The
`Community` workflow that deployed it (`.github/workflows/community.yml`) is removed too. `build:community` stays,
because it builds the website for the hub. The posting script (upstream `deploy/community/scripts/bot.mjs`) moves to
`scripts/community-post.mjs`. It calls the posting API at `COMMUNITY_URL` (REQ-COM-038) with the author's own hub
token taken from the environment, and it has no `--as` option. A backtest's file uploads are retried after a failed
attempt (`1131a3ac`).

implementations:
  - scripts/community-post.mjs
  - package.json

verifies:
  - src/data/community/__tests__/retired-worker.test.ts:has no deploy/community and no community deploy workflow
  - src/data/community/__tests__/retired-worker.test.ts:uploads every file after a 503, exits 0, and prints no token
  - src/data/community/__tests__/retired-worker.test.ts:refuses --as and an address that is not a community base

**Acceptance**
<!-- id: REQ-COMC-008.A1 -->
- The repository has no `deploy/community` directory and no workflow that runs `wrangler`.
<!-- id: REQ-COMC-008.A2 -->
- `npm run build:community` still builds the site.
<!-- id: REQ-COMC-008.A3 -->
- With the server answering 503 once and then 200, `community-post.mjs backtest` uploads every file and exits 0.
<!-- id: REQ-COMC-008.A4 -->
- No hub token is written to the repository or printed by the script.

<!-- id: REQ-COMC-009 -->
## Replies MUST carry thumbs up and down, and posts and replies a copy-link action

Cherry-picks of `40335421` and `bf126541`. Each reply has a thumbs-up and a thumbs-down
(`POST /comments/{id}/useful {on, reason}`, REQ-COM-012). Giving one takes the other away. A post ends with a bar of
thumbs around its score and a replies button that opens the reply box. "Copy link" on a post copies its address, and
on a reply copies the post's address with `#comment-<id>`.

implementations:
  - src/community-shared/post-thread.ts:createPostThread
  - src/community-shared/rules.ts:thumbOn
  - src/community-shared/post-path.ts:postUrl
  - src/community-site/PostPage.tsx:CopyLink

verifies:
  - src/community-shared/__tests__/post-thread.test.ts:a thumb down on a reply the reader thumbed up shows the server's counts
  - src/data/community/__tests__/community-off.test.ts:a reply's thumb down sends its reason and takes the server's counts
  - src/community-site/__tests__/site.test.ts:copies the post's address on the hub, and a reply's with its place
  - src/community-shared/__tests__/rules.test.ts:the reader's own reply shows no active thumbs

**Acceptance**
<!-- id: REQ-COMC-009.A1 -->
- Clicking thumbs-down on a reply that has thumbs-up from the reader shows `useful_count` minus 1 and `flag_count` plus 1, as the server answers.
<!-- id: REQ-COMC-009.A2 -->
- "Copy link" on a reply puts `<hub>/community/t/NSE:RELIANCE/comments/{id}/{slug}#comment-{replyId}` on the clipboard, and opening it scrolls to that reply.
<!-- id: REQ-COMC-009.A3 -->
- The reader's own reply shows no active thumbs.

<!-- id: REQ-COMC-010 -->
## Post links MUST use the post's address without looping

Cherry-picks of `4dbb634b` and `437fe0aa`. The app and the site link to posts with `postHref`, which gives the
address `/t/{T}/comments/{id}/{slug}` (REQ-COM-026), or `/p/{id}` when the title or community is not at hand. The
site's post page then shows the post's own address. A link without its title or community opens the post once and
does not reload in a loop.

implementations:
  - src/community-shared/post-path.ts:postHref
  - src/community-shared/post-path.ts:postIdOf
  - src/community-site/PostPage.tsx:PostPage

verifies:
  - src/community-shared/__tests__/post-href.test.ts:gives the post's address when its title and community are known
  - src/community-shared/__tests__/post-href.test.ts:falls back to /p/<id> without them

**Acceptance**
<!-- id: REQ-COMC-010.A1 -->
- `postHref({id, title:"Breakout above 2,900?", community:"t:NSE:RELIANCE"})` is `/t/NSE:RELIANCE/comments/{id}/breakout_above_2_900`.
<!-- id: REQ-COMC-010.A2 -->
- Opening `/p/{id}` on the site shows the post, and the address bar then shows its full address. There is exactly one navigation.
<!-- id: REQ-COMC-010.A3 -->
- Opening `/p/{id}` for a post that does not exist shows the site's "Page not found" once, with no further navigation.

<!-- id: REQ-COMC-011 -->
## Post text MUST render code blocks and ordered lists as written

Cherry-picks of `4dbb634b`, `25bcf100` and `4865ca92`:
- Fenced code is coloured and can be shown or hidden.
- An ordered list keeps its numbers across blank lines and starts from its first number.
- A code block that declares a script has buttons, numbered per block, to copy it, open it in the editor and, for its
  author, update the post.

implementations:
  - src/data/community/markdown.ts:renderMarkdown
  - src/data/community/markdown.ts:codeBlocks
  - src/community-shared/parts.tsx:MarkdownBody

verifies:
  - src/data/community/__tests__/markdown.test.ts:keeps a list's numbers across blank lines
  - src/data/community/__tests__/post-scripts.test.ts:gives each rendered block its own code, whatever is fenced elsewhere
  - src/data/community/__tests__/post-scripts.test.ts:knows an OakScript indicator or strategy, not Pine or other code
  - src/data/community/__tests__/post-scripts.test.ts:never offers the author their own post's code

**Acceptance**
<!-- id: REQ-COMC-011.A1 -->
- A list `3.`, blank line, `4.` renders as one list numbered 3 and 4.
<!-- id: REQ-COMC-011.A2 -->
- A post with two script blocks shows two sets of buttons, and each acts on its own block.
<!-- id: REQ-COMC-011.A3 -->
- A hidden code block stays hidden until it is shown.
<!-- id: REQ-COMC-011.A4 -->
- A code block that declares no script shows no copy, "Open in editor" or update buttons, and a reader who is not the author sees no update button.

<!-- id: REQ-COMC-012 -->
## Authors MUST be able to edit a post on its own page, with its chart replaceable

Cherry-pick of `7e280a5a`. The post's author edits it on `/p/{id}/edit` on the site, or in the panel's editor. The
text can be changed, and the chart can be replaced (with a snapshot or the current chart) or removed
(`PATCH /posts/{id}`, REQ-COM-027). An idea's or a backtest's chart cannot be changed, and its editor does not offer
it.

implementations:
  - src/data/community/api.ts:api
  - src/community-shared/rules.ts:chartEditable
  - src/community-shared/rules.ts:notAuthorText
  - src/community-site/EditPost.tsx
  - src/window/right-rail/community/PostEditor.tsx

verifies:
  - src/data/community/__tests__/community-off.test.ts:edits a post's text and chart
  - src/community-shared/__tests__/rules.test.ts:an idea's (or a backtest's) editor has no chart controls; an analysis's has
  - src/community-shared/__tests__/rules.test.ts:the edit page says only the author can edit, to anyone else

**Acceptance**
<!-- id: REQ-COMC-012.A1 -->
- Replacing an analysis's chart with a snapshot shows the new picture after saving, not a cached old one.
<!-- id: REQ-COMC-012.A2 -->
- The editor of an idea shows no chart controls.
<!-- id: REQ-COMC-012.A3 -->
- `/p/{id}/edit` opened by someone other than the author shows that only the author can edit.

<!-- id: REQ-COMC-013 -->
## An indicator in a post MUST open in the script editor tied to its post

Cherry-pick of `bd590693`. A code block that declares an `indicator(…)` or a `strategy(…)` opens in the script editor
as a script tied to the post. Pine source (`//@version=`) is not opened. A reader's tied script says when the author
has changed the code in the post. The author's tied script can put its new code into the post. Share and Export use
the editor's latest text.

implementations:
  - src/data/community/post-scripts.ts:openPostScript
  - src/data/community/post-scripts.ts:newerCode
  - src/data/community/post-scripts.ts:scriptTitle

verifies:
  - src/data/community/__tests__/post-scripts.test.ts:opens as a script named after it, tied to the post; a second one of that name is numbered
  - src/data/community/__tests__/post-scripts.test.ts:offers a reader the author's new code once, until taken or skipped
  - src/data/community/__tests__/post-scripts.test.ts:a Pine block is not opened

**Acceptance**
<!-- id: REQ-COMC-013.A1 -->
- "Open in editor" on a block declaring `indicator("RSI band")` opens a script named "RSI band" tied to the post. A second open of it is named "RSI band 2".
<!-- id: REQ-COMC-013.A2 -->
- After the author edits the block, the reader's tied script shows that the post's code changed (the post's `edited_at` is newer).
<!-- id: REQ-COMC-013.A3 -->
- A block starting with `//@version=5` shows no "Open in editor".

<!-- id: REQ-COMC-014 -->
## Members MUST be able to ring a community's bell and get its new posts

Cherry-pick of `8fe53704` without its e-mail part. A ticker, General, Backtests and Announcements each have a bell
(`POST`/`DELETE /communities/{id}/bell`, REQ-COM-033). A new post there arrives as a `post` notification in the app's
pop-ups and in the site's notifications, showing the community's title.

implementations:
  - src/data/community/api.ts:api
  - src/community-site/Bell.tsx:BellButton
  - src/data/community/notifications.ts:startNotifications

verifies:
  - src/data/community/__tests__/community-off.test.ts:rings a community's bell, and a refusal carries the hub's message

**Acceptance**
<!-- id: REQ-COMC-014.A1 -->
- Ringing the bell on `t:NSE:RELIANCE` shows it as on after a restart (`belled` from the server).
<!-- id: REQ-COMC-014.A2 -->
- Another member's new post there shows a pop-up with the community, author and title, and opens the post when clicked.
<!-- id: REQ-COMC-014.A3 -->
- When the hub refuses the bell (a banned member's 403), the hub's message is shown and the bell stays off.

<!-- id: REQ-COMC-015 -->
## The site and panel MUST show the Backtests section with its cards and pages

Cherry-picks of `89b09adb`, `d6c6405c`, `c6686fdc`, `3fddf648`, `df88ee0b` and `fe64409d`. Backtests have a section
of their own on Home and at `/backtests`. A card shows one tag per value, saying what it is (Timeframe, Period,
Stocks, Trades), and the headline figures instead of text. A backtest's page shows metrics by year and by period,
the highlighted rules and a stock browser that reads the backtest's files (`/backtests/{id}/…`, REQ-COM-031). Its
text can be selected.

implementations:
  - src/community-site/Backtest.tsx:BacktestTags
  - src/community-site/Backtest.tsx:StockDetail
  - src/community-shared/rules.ts:backtestTags
  - src/community-shared/rules.ts:stockMissing

verifies:
  - src/community-shared/__tests__/rules.test.ts:a backtest card's tags say what each value is
  - src/data/community/__tests__/community-off.test.ts:loads a stock of a backtest with the files' version
  - src/community-shared/__tests__/rules.test.ts:a stock file the hub doesn't have is a stock with no data

**Acceptance**
<!-- id: REQ-COMC-015.A1 -->
- A backtest card shows the tags `Timeframe`, `Period`, `Stocks` and `Trades` with their values, and no body text.
<!-- id: REQ-COMC-015.A2 -->
- Picking a stock in the browser loads `/backtests/{id}/s/{SYMBOL}.json?v={files_version}` and shows its trades.
<!-- id: REQ-COMC-015.A3 -->
- A missing stock file shows that the stock has no data, and the rest of the page stays.

<!-- id: REQ-COMC-016 -->
## The site and panel MUST show the Announcements section and posts with pictures

Cherry-picks of `719c5275`, `2b995690` and `a4c8744e`. Announcements have a section on Home and at `/announcements`.
A post may show a picture, which has no snapshot caption when it carries no chart. Only admins see "New
announcement".

implementations:
  - src/community-site/Announcements.tsx:AnnouncementsPage
  - src/community-site/Announcements.tsx:canAnnounce
  - src/community-site/ui.tsx:Snapshot
  - src/community-shared/rules.ts:snapshotCaption

verifies:
  - src/community-shared/__tests__/rules.test.ts:a picture with no chart has no snapshot caption
  - src/community-site/__tests__/site.test.ts:only an admin gets the New announcement button

**Acceptance**
<!-- id: REQ-COMC-016.A1 -->
- An announcement with a picture and no chart shows the picture without a snapshot caption.
<!-- id: REQ-COMC-016.A2 -->
- A member sees no "New announcement" button. An admin does.

<!-- id: REQ-COMC-017 -->
## Pages MUST show no zeros or "nothing yet" before their data arrives

Cherry-pick of `97e4db88`. While a site page's data is loading, its counts and lists show placeholders. "No posts
yet", "0 replies" and the like appear only once the server has answered.

implementations:
  - src/community-shared/rules.ts:emptyState
  - src/community-site/TickerPage.tsx:Discussion
  - src/community-site/Home.tsx:Home

verifies:
  - src/community-shared/__tests__/rules.test.ts:no 'nothing yet' while the answer is held back; the empty text once it came with nothing

**Acceptance**
<!-- id: REQ-COMC-017.A1 -->
- With the server's answer held back, a ticker page shows placeholders and no "0".
<!-- id: REQ-COMC-017.A2 -->
- An answer with no posts then shows the empty-state text.

<!-- id: REQ-COMC-018 -->
## Suggestions MUST show the hub's status and the fork repository's issues

Suggestions keep upstream's page and panel views (`/suggestions`, `/suggestions/new`, support with a reason). Their
status, note and issue link come from the hub (REQ-COM-035, REQ-COM-036), and the client builds no issue address
itself. Admins can set the status, promote a suggestion and import an issue. When the hub answers 501 with
`new_issue_url`, that page opens.

implementations:
  - src/community-site/SuggestionsPage.tsx:SuggestionsPage
  - src/community-site/PostPage.tsx:PostPage
  - src/data/community/api.ts:api

verifies:
  - src/data/community/__tests__/community-off.test.ts:a Promote that the hub answers 501 carries the new issue's page

**Acceptance**
<!-- id: REQ-COMC-018.A1 -->
- A suggestion with `issue_url` `https://github.com/selvakumarEsra/opentrader/issues/12` links there.
<!-- id: REQ-COMC-018.A2 -->
- An admin's Promote that answers 501 opens the answer's `new_issue_url`.
<!-- id: REQ-COMC-018.A3 -->
- A member sees no status controls.

<!-- id: REQ-COMC-019 -->
## Each fork release MUST carry the website as an archive the hub pins

The hub serves the website from its `mdh-web` image (hub REQ-REL-019). It gets the build from the fork's release,
not from a build of its own. Each app release of `selvakumarEsra/opentrader` attaches `community-site.tar.gz`, the
`vite build --mode community` output with `index.html` at the archive's root, and `community-site.tar.gz.sha256`.
The hub pins the release and the archive's sha256 in its `webapp/site/fork.json` and checks it when it builds the
image. The build sets no hub address and no upstream server: the site reads its origin in the browser
(REQ-COMC-004). A failed archive leaves the release a draft, as a failed plugin does. The upstream repository
attaches none.

implementations:
  - .github/workflows/release.yml

verifies:
  - src/release/__tests__/plugin-workflows.test.ts:is built in the fork only, from the release's tag, with the community build
  - src/release/__tests__/plugin-workflows.test.ts:packages dist-community at the archive's root with its sha256, and uploads both to the draft release
  - src/release/__tests__/plugin-workflows.test.ts:holds the release back when it fails
  - src/release/__tests__/upstream-hosts.test.ts:the release workflow's builds set no upstream host and leave community off

**Acceptance**
<!-- id: REQ-COMC-019.A1 -->
- A fork release `vX.Y.Z` has the assets `community-site.tar.gz` and `community-site.tar.gz.sha256`. Unpacked, the archive has `index.html` at its root, and its scripts load from `/community/assets/`.
<!-- id: REQ-COMC-019.A2 -->
- If the archive's build fails, the release stays a draft.
<!-- id: REQ-COMC-019.A3 -->
- The release workflow sets no `VITE_*` variable for the archive and names no `*.opentrader.markets` host.

<!-- id: REQ-COMC-020 -->
## An idea on a listing the hub does not price MUST state its price and show it as not tracked

The hub prices a new idea from its Market API on the Indian exchanges only (hub REQ-COM-023: NSE, BSE, NFO, BFO, CDS,
BCD, MCX). On any other listing it takes the price the author states, `idea.ref_price`, a number above 0 and at most
10,000,000 (else 400); without it, it answers 503. Such an idea is answered `price_source: "client"`. It is never
settled: it stays pending, ends `untriggered` after its expiry and is left out of the track record.

For a public idea on such a listing, the Community panel and the website send `ref_price`. The panel fills a "Price
now" field with the listing's last daily close, read as a private idea reads its price (`lastDailyClose`), when the
app has the listing's daily bars. The website has no bars for these listings, so the author types it. Both refuse a
price the hub would refuse before sending it. An idea on an Indian listing sends none. An idea answered
`price_source: "client"` shows "price stated by the author, not tracked". The hub's 503 ("No price") and its 400 about
`ref_price` read as plain sentences. The texts are in every dictionary.

implementations:
  - src/community-shared/idea-price.ts:hubPricesTicker
  - src/community-shared/idea-price.ts:statedPriceError
  - src/community-shared/idea-price.ts:ideaErrorText
  - src/community-shared/idea-price.ts:clientPriced
  - src/data/community/private-ideas.ts:lastDailyClose
  - src/window/right-rail/community/CommunityPanel.tsx:CommunityPanel
  - src/community-site/Compose.tsx:Compose
  - src/community-shared/parts.tsx:IdeaLevels
  - src/community-site/PostPage.tsx:PostPage

verifies:
  - src/community-shared/__tests__/idea-price.test.ts:the hub prices Indian listings; any other states its price
  - src/community-shared/__tests__/idea-price.test.ts:a stated price is above 0 and at most 10,000,000, as the hub takes it
  - src/community-shared/__tests__/idea-price.test.ts:an idea the author priced is client-priced; the hub's and an older hub's are not
  - src/data/community/__tests__/private-ideas.test.ts:the price now is the last daily close, none without daily bars
  - src/data/community/__tests__/community-off.test.ts:an idea on NASDAQ:AAPL carries the stated price as ref_price, and an idea on NSE none
  - src/data/community/__tests__/community-off.test.ts:the hub's 503 and 400 for an idea's price read plainly

**Acceptance**
<!-- id: REQ-COMC-020.A1 -->
- A long idea on `NASDAQ:AAPL` posted from the panel with daily bars closing at 198.50 sends `"ref_price": 198.5`; an idea on `NSE:ABB` sends no `ref_price`.
<!-- id: REQ-COMC-020.A2 -->
- The hub's answer `price_source: "client"` shows "price stated by the author, not tracked" in the panel and on the website's post page; `"hub"` or no field shows the usual "levels locked at posting".
<!-- id: REQ-COMC-020.A3 -->
- A 503 "No price for $NASDAQ:AAPL…" shows "No price for NASDAQ:AAPL right now, so the idea can't be tracked. Try again later."; a 400 naming `ref_price` shows "The price now is a number above 0 and at most 10,000,000."; a price of 0 or 20,000,000 is refused before sending.

<!-- id: REQ-COMC-021 -->
## The client MUST read the hub's profile curve and check pictures as the hub does

The hub's `Profile.curve[].result` can be null (an idea settled with no result kept). The client's contract types it
`number | null`, and the profile page draws such a point grey instead of as a loss. The hub stores a picture only if it
is a WebP, PNG or JPEG of at most 1.5 MB once decoded (`parseImage`). The client checks the same rules before it sends
a picture, in the Community panel's new post and snapshot, the post editor and `scripts/community-post.mjs`. It shows
"The picture is not valid: send a WebP, PNG or JPEG." or "The picture is too large: 1.5 MB at most." and sends
nothing.

implementations:
  - src/community-shared/contract.ts
  - src/community-site/ProfilePage.tsx:curveDotColor
  - src/data/community/chart-share.ts:pictureError
  - src/data/community/chart-share.ts:pictureUpload
  - scripts/community-post.mjs

verifies:
  - src/community-site/__tests__/site.test.ts:a curve point without a result is drawn grey, not as a loss
  - src/community-shared/__tests__/idea-price.test.ts:only WebP, PNG or JPEG of at most 1.5 MB
  - src/community-shared/__tests__/idea-price.test.ts:an upload over the limit is refused before it is sent

**Acceptance**
<!-- id: REQ-COMC-021.A1 -->
- A profile whose curve has a point `{"result": null}` renders, with that point grey.
<!-- id: REQ-COMC-021.A2 -->
- A 1,500,001-byte WebP chart picture is refused with "The picture is too large: 1.5 MB at most." and no request is sent; a GIF is refused as not valid.
