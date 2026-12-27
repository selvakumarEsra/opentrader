/*
 * CommunityPanel — right-rail "community" tab: posts per ticker (NSE:RELIANCE,
 * NASDAQ:AAPL) and in General, served by the owner's market data hub under
 * `<hub>/community` (specs/hub-community.md). With the Community off, it holds
 * the private ideas alone (REQ-COMC-006). The website
 * (src/community-site) is the full design of the same content; the panel
 * keeps a compact one.
 *
 * The header picks what the list shows: the ticker of the active chart (the
 * default: it follows the chart), my tickers, all posts, General, or any
 * ticker typed in. Newest / Most useful sort it. Every post has a type
 * (idea, analysis, question, post-mortem); an idea carries locked levels
 * and settles against price. A post opens in the panel with its replies;
 * writing, rating and reporting need an account (data/community/session.ts).
 * The panel also sends chart snapshots to the account (for posts written on
 * the website) and syncs the member's tickers with the active watchlist.
 * Private ideas (#436) are kept in this app only, on any symbol and without
 * an account: they show under "My private ideas" and on their chart's list.
 */
import { For, Match, Show, Switch, createEffect, createMemo, createResource, createSignal, on, onCleanup, onMount } from "solid-js";
import { Icon } from "../../../components/Icon";
import { IconButton } from "../../../components/IconButton";
import { PanelHeader } from "../../../components/PanelHeader";
import { SegmentedControl } from "../../../components/SegmentedControl";
import * as kv from "../../../data/kv";
import { plainText } from "../../../data/community/markdown";
import { COMMUNITY_ENABLED, COMMUNITY_URL, GENERAL, api, myTickers, tickerCommunityId, type Post, type PostType, type Sort } from "../../../data/community/api";
import { AuthImage } from "../../../community-shared/AuthImage";
import { communityPrefix } from "../../../community-shared/post-path";
import { TYPE_LABEL, TYPES } from "../../../data/community/format";
import { chartBridge, pictureUpload, type ChartCapture } from "../../../data/community/chart-share";
import { shortIntervalLabel } from "../../chart/interval-favorites";
import { initSession, me, ready, refreshMe, signOut } from "../../../data/community/session";
import { watchlistStore, listItems, isSectionId } from "../../../data/watchlist-store";
import { PostView } from "./PostView";
import { PostEditor } from "./PostEditor";
import { AboutView, AccountView, NotificationsView } from "./MoreViews";
import { openPost, startNotifications, unread } from "../../../data/community/notifications";
import { postUpdateRequest, shareRequest, takePostUpdate, takeShare } from "../../../data/community/share";
import { bodyWithScript, tieSharedPost } from "../../../data/community/post-scripts";
import { loadScript } from "../../../data/oakscript-store";
import { ModQueue } from "./ModQueue";
import { LevelsForm, PrivateBadge, PrivateIdeaRow, PrivateIdeaView, createLevels } from "./PrivateIdeas";
import { createPrivateIdea, lastDailyClose, privateIdeas, settlePrivateIdeas } from "../../../data/community/private-ideas";
import { hubPricesTicker, ideaErrorText, statedPriceError } from "../../../community-shared/idea-price";
import { isEconomicSymbol } from "../../../data/datafeed";
import { isLocalSymbol } from "../../../data/local-series";
import { isSpreadSymbol } from "../../../data/spread-symbol";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Age, Author, AuthorRecord, BotBadge, ErrorBanner, ExternalLink, MarkdownBody, PostState, RULES_URL, SignInBox, TypeBadges, errorText } from "../../../community-shared/parts";
import { translate, translatePlural, translateWith } from "../../../i18n/translator";
import { SelectControl } from "../../../components/form";

/** "chart" (follows the chart), "following" (my tickers), "all", "private" (my private ideas), or a community id. */
type Source = string;
type View =
  | { kind: "list" }
  | { kind: "post"; id: string; openChart?: boolean }
  /** `body`: the text to start from (the editor's script code put in); `script`: the script tied to the post then. */
  | { kind: "edit"; post: Post; body?: string; script?: string }
  | { kind: "private"; id: string }
  | { kind: "compose" }
  | { kind: "signin" }
  | { kind: "queue" }
  | { kind: "account" }
  | { kind: "notifications" }
  | { kind: "about" };

const SOURCE_KEY = "ot:community:source";
const SORT_KEY = "ot:community:sort";
/** The website: the hub's community base (REQ-COMC-001.A3). */
const WEBSITE = COMMUNITY_URL;

const SORTS = [
  { id: "new" as const, label: "Newest" },
  { id: "useful" as const, label: "Most useful" },
];

const disclaimerText = "Posts are members' opinions, not financial advice.";

/** A symbol the Community can hold public posts on (REQ-COMC-005): an `EXCHANGE:SYMBOL` listing, not an imported
 *  series, a formula or an economic series (the hub still refuses a ticker it doesn't serve, with its message). */
function publicSymbol(symbol: string | undefined): boolean {
  if (!COMMUNITY_ENABLED || !symbol || isLocalSymbol(symbol) || isSpreadSymbol(symbol) || isEconomicSymbol(symbol)) return false;
  return tickerCommunityId(symbol) !== null;
}

const sameSymbol = (a: string, b: string | undefined) => !!b && a.toUpperCase() === b.toUpperCase();

/** The active watchlist's listings that have a community (REQ-COMC-005.A3): `EXCHANGE:SYMBOL` only. */
function watchlistTickers(): string[] {
  const l = watchlistStore.active();
  if (!l) return [];
  return myTickers(listItems(l).filter((id) => !isSectionId(id)));
}

type Props = { symbol?: string };

export function CommunityPanel(props: Props) {
  const saved = kv.getItem(SOURCE_KEY);
  // Community off (REQ-COMC-006.A5): the panel holds the private ideas only.
  const [source, setSource] = createSignal<Source>(
    !COMMUNITY_ENABLED ? "private" : saved && (saved === "chart" || saved === "following" || saved === "all" || saved === "private" || saved === GENERAL || saved.startsWith("t:")) ? saved : "chart",
  );
  const savedSort = kv.getItem(SORT_KEY);
  const [sort, setSort] = createSignal<Sort>(savedSort === "useful" ? "useful" : "new");
  const [view, setView] = createSignal<View>({ kind: "list" });
  /** Where the sign-in view goes back to. */
  let afterSignIn: View = { kind: "list" };
  const [error, setError] = createSignal<string | null>(null);
  const [notice, setNotice] = createSignal<string | null>(null);
  const [pickerOpen, setPickerOpen] = createSignal(false);
  const [menuOpen, setMenuOpen] = createSignal(false);

  createEffect(() => kv.setItem(SOURCE_KEY, source()));
  createEffect(() => kv.setItem(SORT_KEY, sort()));
  onMount(() => void initSession().then(startNotifications));

  /** A snapshot of the active chart, sent to the account: picked on the website when posting there. */
  const sendSnapshot = async () => {
    setError(null);
    try {
      const c = await chartBridge()?.capture();
      if (!c) return setError("No chart to send: open a chart first.");
      const pic = await pictureUpload(c.image);
      await api.addSnapshot(c.chart, pic.image, pic.imageType);
      setNotice(`Snapshot of ${c.chart.symbol}, ${shortIntervalLabel(c.chart.interval)} sent. Attach it to a post or a reply on the website.`);
    } catch (e) {
      setError(errorText(e));
    }
  };
  // "Share to Community" elsewhere in the app: the composer, or the snapshot sent (after a sign-in when needed).
  let pendingSnapshot = false;
  createEffect(on(shareRequest, (s) => {
    if (!s) return;
    if (s.snapshotOnly) {
      takeShare();
      if (me()) void sendSnapshot();
      else {
        pendingSnapshot = true;
        afterSignIn = { kind: "list" };
        setView({ kind: "signin" });
      }
      return;
    }
    if (me()) setView({ kind: "compose" });
    else {
      afterSignIn = { kind: "compose" };
      setView({ kind: "signin" });
    }
  }));
  // A notification's pop-up asked for its post.
  createEffect(on(openPost, (o) => o && setView({ kind: "post", id: o.id, openChart: o.openChart })));
  // The script editor's "Update post on Community": the post in the editor, its code block holding the script's code.
  createEffect(on(postUpdateRequest, (r) => {
    if (!r) return;
    takePostUpdate();
    setError(null);
    if (!me()) {
      afterSignIn = { kind: "post", id: r.postId };
      setView({ kind: "signin" });
      return;
    }
    void api.post(r.postId).then(
      ({ post }) => {
        const script = loadScript(r.scriptId);
        const body = script && post.own && !post.deleted && !post.removed ? bodyWithScript(post, script) : null;
        // The list shows why (the post view has no room for it).
        if (body === null) {
          setView({ kind: "list" });
          setError(translateWith("This post no longer holds the code of \"{0}\".", script?.name ?? ""));
          return;
        }
        setView({ kind: "edit", post, body, script: r.scriptId });
      },
      (e) => {
        setView({ kind: "list" });
        setError(errorText(e));
      },
    );
  }));

  // A symbol the Community holds no posts on (an imported series, a plugin's...) has no community: only its private ideas.
  const chartCommunity = () => (props.symbol && publicSymbol(props.symbol) ? tickerCommunityId(props.symbol) : null);
  /** The single community shown, or null for a feed. */
  const communityId = createMemo(() => {
    const s = source();
    if (s === "chart") return chartCommunity();
    if (s === "following" || s === "all" || s === "private") return null;
    return s;
  });

  const [info, { mutate: setInfo, refetch: refetchInfo }] = createResource(
    () => [communityId(), me()?.user.name ?? ""] as const,
    ([id]) => (id && me() ? api.community(id).then((r) => r.community).catch(() => null) : Promise.resolve(null)),
  );

  // ── The list ──────────────────────────────────────────────────────────
  const [posts, setPosts] = createSignal<Post[]>([]);
  const [nextOffset, setNextOffset] = createSignal<number | null>(null);
  const [loading, setLoading] = createSignal(false);
  let loadSeq = 0;

  const fetchPage = (offset: number) => {
    const id = communityId();
    const s = source();
    if (id) return api.posts(id, sort(), offset);
    if (s === "following") return api.feed("following", sort(), offset);
    if (s === "all") return api.feed("all", sort(), offset);
    return Promise.resolve({ posts: [] as Post[], next_offset: null });
  };

  const reload = async () => {
    const seq = ++loadSeq;
    setLoading(true);
    setError(null);
    try {
      // Anonymous reads are off on the hub: nothing is asked while signed out.
      if (!me() || source() === "private") {
        setPosts([]);
        setNextOffset(null);
        return;
      }
      const r = await fetchPage(0);
      if (seq !== loadSeq) return;
      setPosts(r.posts);
      setNextOffset(r.next_offset);
    } catch (e) {
      if (seq === loadSeq) {
        setPosts([]);
        setError(errorText(e));
      }
    } finally {
      if (seq === loadSeq) setLoading(false);
    }
  };

  const loadMore = async () => {
    const offset = nextOffset();
    if (offset === null || loading()) return;
    setLoading(true);
    try {
      const r = await fetchPage(offset);
      setPosts((p) => [...p, ...r.posts.filter((n) => !p.some((o) => o.id === n.id))]);
      setNextOffset(r.next_offset);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setLoading(false);
    }
  };

  createEffect(on([communityId, source, sort, () => me()?.user.name, ready], () => { if (ready()) void reload(); }));

  // ── Navigation ────────────────────────────────────────────────────────
  const needSignIn = () => {
    afterSignIn = view().kind === "signin" ? { kind: "list" } : view();
    setView({ kind: "signin" });
  };
  const choose = (s: Source) => {
    setSource(s);
    setPickerOpen(false);
    setView({ kind: "list" });
  };

  const toggleFollow = async () => {
    const c = info();
    if (!c) return;
    if (!me()) return needSignIn();
    try {
      await api.follow(c.id, !c.followed);
      setInfo({ ...c, followed: !c.followed });
      void refreshMe();
    } catch (e) {
      setError(errorText(e));
    }
  };

  /** The bell: a notification for each new post in this community. */
  const toggleBell = async () => {
    const c = info();
    if (!c) return;
    if (!me()) return needSignIn();
    try {
      await api.bell(c.id, !c.belled);
      setInfo({ ...c, belled: !c.belled });
    } catch (e) {
      setError(errorText(e));
    }
  };

  /** The member's tickers become the active watchlist's. */
  const syncTickers = async () => {
    setError(null);
    const list = watchlistTickers();
    if (!list.length) return setError("The active watchlist has no listings with a community.");
    try {
      const r = await api.setTickers(list);
      await refreshMe();
      const n = r.follows.filter((f) => f.kind === "ticker").length;
      setNotice(translateWith("Your tickers are the {0} tickers of the watchlist \"{1}\".", n, watchlistStore.active()?.name ?? ""));
    } catch (e) {
      setError(errorText(e));
    }
  };

  const isMod = () => {
    const m = me()?.moderates;
    return m === "all" || (Array.isArray(m) && m.length > 0);
  };

  // A click outside closes the picker and the menu.
  let headerRef: HTMLDivElement | undefined;
  const onDocDown = (e: PointerEvent) => {
    if (headerRef && !headerRef.contains(e.target as Node)) {
      setPickerOpen(false);
      setMenuOpen(false);
    }
  };
  document.addEventListener("pointerdown", onDocDown, true);
  onCleanup(() => document.removeEventListener("pointerdown", onDocDown, true));

  const label = (id: string) => (id === GENERAL ? "General" : id.slice(2));
  const sourceLabel = () => {
    const s = source();
    if (s === "chart") return chartCommunity() ? label(chartCommunity()!) : "This chart";
    if (s === "following") return "My tickers";
    if (s === "all") return "All posts";
    if (s === "private") return "My private ideas";
    return label(s);
  };

  // ── Header ────────────────────────────────────────────────────────────
  const [tickerInput, setTickerInput] = createSignal("");
  const goTicker = () => {
    const id = tickerCommunityId(tickerInput());
    if (id) {
      setTickerInput("");
      choose(id);
    }
  };

  const Picker = () => (
    <div class="ot-popover cm-picker" role="menu">
      <Show when={COMMUNITY_ENABLED} fallback={<button type="button" class="ot-menu-item" onClick={() => choose("private")}><span class="ot-menu-item__label">My private ideas</span></button>}>
      <button type="button" class="ot-menu-item" onClick={() => choose("chart")}>
        <span class="ot-menu-item__label">{chartCommunity() ? label(chartCommunity()!) : "Chart symbol"}<span class="cm-muted"> · this chart</span></span>
      </button>
      <button type="button" class="ot-menu-item" onClick={() => choose("following")}><span class="ot-menu-item__label">My tickers</span></button>
      <button type="button" class="ot-menu-item" onClick={() => choose("all")}><span class="ot-menu-item__label">All posts</span></button>
      <button type="button" class="ot-menu-item" onClick={() => choose(GENERAL)}><span class="ot-menu-item__label">General</span></button>
      <button type="button" class="ot-menu-item" onClick={() => choose("private")}><span class="ot-menu-item__label">My private ideas</span></button>
      <Show when={me()?.follows.some((f) => f.kind === "ticker")}>
        <div class="cm-picker-section">My tickers</div>
        <For each={me()!.follows.filter((f) => f.kind === "ticker")}>
          {(f) => (
            <button type="button" class="ot-menu-item" onClick={() => choose(f.id)}><span class="ot-menu-item__label">{label(f.id)}</span></button>
          )}
        </For>
      </Show>
      <div class="cm-picker-section">Go to a ticker</div>
      <div class="cm-picker-input">
        <input
          class="cm-input"
          placeholder="Listing, e.g. NSE:RELIANCE"
          value={tickerInput()}
          onInput={(e) => setTickerInput(e.currentTarget.value.toUpperCase())}
          onKeyDown={(e) => e.key === "Enter" && goTicker()}
        />
      </div>
      </Show>
    </div>
  );

  const item = (text: string, fn: () => void) => (
    <button type="button" class="ot-menu-item" onClick={() => { setMenuOpen(false); fn(); }}><span class="ot-menu-item__label">{text}</span></button>
  );

  const Menu = () => (
    <div class="ot-popover cm-menu" role="menu">
      <Show when={me()} fallback={<Show when={COMMUNITY_ENABLED}>{item("Sign in", needSignIn)}</Show>}>
        <div class="cm-menu-user">Signed in as <strong>{me()!.user.name}</strong></div>
        <button type="button" class="ot-menu-item" onClick={() => { setMenuOpen(false); setView({ kind: "notifications" }); }}>
          <span class="ot-menu-item__label">Notifications<Show when={unread() > 0}><span class="cm-count">{unread()}</span></Show></span>
        </button>
        <Show when={WEBSITE}>{item("My profile and record", () => void openUrl(`${WEBSITE}/u/${encodeURIComponent(me()!.user.name)}`))}</Show>
        {item("Account", () => setView({ kind: "account" }))}
        <Show when={chartBridge()}>{item("Send snapshot to Community", () => void sendSnapshot())}</Show>
        {item("Sync my tickers with the watchlist", () => void syncTickers())}
        <Show when={isMod()}>{item("Moderation queue", () => setView({ kind: "queue" }))}</Show>
        {item("Sign out", () => void signOut())}
      </Show>
      <div class="ot-popover-separator cm-menu-separator" />
      <Show when={WEBSITE}>
        {item("Open the Community website", () => void openUrl(WEBSITE))}
        {item("Suggest a feature", () => void openUrl(`${WEBSITE}/suggestions`))}
      </Show>
      <Show when={RULES_URL}>{item("Community guidelines", () => void openUrl(RULES_URL!))}</Show>
    </div>
  );

  // ── Views ─────────────────────────────────────────────────────────────
  const PostRow = (p: { post: Post }) => (
    <div class="cm-post-row is-plain" role="button" tabIndex={0} onClick={() => setView({ kind: "post", id: p.post.id })} onKeyDown={(e) => e.key === "Enter" && setView({ kind: "post", id: p.post.id })}>
      <div class="cm-post-main">
        <div class="cm-meta">
          <TypeBadges post={p.post} />
          <Show when={!communityId()}>
            <button type="button" class="cm-community-link" onClick={(e) => { e.stopPropagation(); choose(p.post.community.id); }}>{label(p.post.community.id)}</button>
          </Show>
        </div>
        <div class="cm-post-title">{p.post.title}</div>
        <Show when={p.post.excerpt}><div class="cm-post-excerpt">{plainText(p.post.excerpt)}</div></Show>
        <div class="cm-meta">
          <Author name={p.post.author} />
          <BotBadge show={p.post.author_bot} />
          <AuthorRecord post={p.post} />
          <span class="cm-dot">·</span>
          <Age at={p.post.created_at} />
        </div>
        <div class="cm-meta">
          <span>{translateWith("{0} useful", p.post.useful_count)}</span>
          <span class="cm-dot">·</span>
          <span class="cm-comment-count"><Icon name="community-comment" size={18} />{p.post.comment_count}</span>
          <PostState post={p.post} />
        </div>
      </div>
      <Show when={p.post.image_url}>
        <AuthImage class="cm-thumb" path={p.post.image_url!} alt="" />
      </Show>
    </div>
  );

  /** The private ideas the list shows: all of them, or the chart symbol's. */
  const shownPrivate = createMemo(() => {
    const s = source();
    if (s === "private") return privateIdeas();
    if (s === "chart") return privateIdeas().filter((i) => sameSymbol(i.symbol, props.symbol));
    return [];
  });
  createEffect(on(() => shownPrivate().length > 0, (any) => { if (any) void settlePrivateIdeas(); }));
  // Kept up to date while shown: a session may close meanwhile.
  const settleTimer = setInterval(() => { if (view().kind === "list" && shownPrivate().length) void settlePrivateIdeas(); }, 5 * 60_000);
  onCleanup(() => clearInterval(settleTimer));

  const PrivateList = () => (
    <For each={shownPrivate()}>
      {(i) => <PrivateIdeaRow idea={i} showSymbol={source() === "private"} onOpen={() => setView({ kind: "private", id: i.id })} />}
    </For>
  );

  const ListView = () => (
    <>
      {/* Private ideas are newest first: they have no readers to find them useful. */}
      <Show when={source() !== "private"}>
        <div class="cm-toolbar">
          <SegmentedControl items={SORTS} value={sort()} onChange={setSort} ariaLabel="Sort" />
        </div>
      </Show>
      <div class="cm-scroll">
        <Show when={info()}>
          <div class="cm-info">
            <div class="cm-info-row">
              <div class="cm-info-title">{label(info()!.id)}</div>
              <div class="cm-info-actions">
                <IconButton
                  aria-pressed={info()!.belled}
                  aria-label={info()!.belled ? "Stop notifying me of new posts" : "Notify me of new posts"}
                  title={info()!.belled ? "Stop notifying me of new posts" : "Notify me of new posts"}
                  onClick={() => void toggleBell()}
                >
                  <Icon name={info()!.belled ? "community-bell-on" : "community-bell"} size={18} />
                </IconButton>
                <Show when={info()!.kind === "ticker"}>
                  <button type="button" class={"cm-btn is-small" + (info()!.followed ? "" : " is-primary")} onClick={toggleFollow}>
                    {info()!.followed ? "In my tickers" : "Add to my tickers"}
                  </button>
                </Show>
              </div>
            </div>
            <Show when={info()!.description}><div class="cm-muted">{info()!.description}</div></Show>
            <div class="cm-muted">
              {translatePlural(info()!.post_count, { one: "{0} post", other: "{0} posts" }, info()!.post_count)}
              {" · "}
              <ExternalLink href={`${WEBSITE}${communityPrefix(info()!.id)}`}>Open ideas and record on the website</ExternalLink>
              <Show when={info()!.post_count > 0}>
                {" · "}
                <button type="button" class="cm-community-link is-small" onClick={() => setView({ kind: "about" })}>Moderators and log</button>
              </Show>
            </div>
          </div>
        </Show>
        <ErrorBanner text={error()} onClose={() => setError(null)} />
        <Show when={notice()}>
          <div class="cm-notice" role="status"><span>{notice()}</span><button type="button" class="cm-error-close" aria-label="Close" onClick={() => setNotice(null)}>×</button></div>
        </Show>
        <Switch>
          <Match when={source() !== "private" && !me() && ready()}>
            <PrivateList />
            <SignInBox error={null} onError={setError} onSignedIn={() => void reload()} />
          </Match>
          <Match when={source() === "private"}>
            <Show when={shownPrivate().length} fallback={<div class="ot-empty-state">No private ideas yet. Write one with New post: it stays on this computer.</div>}>
              <PrivateList />
            </Show>
          </Match>
          <Match when={source() === "chart" && !chartCommunity()}>
            <PrivateList />
            <div class="ot-empty-state">This symbol has no community.</div>
          </Match>
          <Match when={true}>
            <PrivateList />
            <For
              each={posts()}
              fallback={
                <Show when={!loading() && !shownPrivate().length}>
                  <div class="ot-empty-state">
                    {source() === "following" ? "No posts on your tickers yet." : "No posts yet. Start the discussion."}
                  </div>
                </Show>
              }
            >
              {(p) => <PostRow post={p} />}
            </For>
            <Show when={loading()}><div class="ot-empty-state">Loading…</div></Show>
            <Show when={nextOffset() !== null && !loading()}>
              <button type="button" class="cm-more" onClick={loadMore}>Show more</button>
            </Show>
          </Match>
        </Switch>
        <div class="cm-disclaimer">{disclaimerText}</div>
      </div>
    </>
  );

  const Composer = () => {
    // A share request from elsewhere fills the post in.
    const seed = takeShare();
    const targets = createMemo(() => {
      const list: { id: string; title: string }[] = [];
      const add = (id: string | null | undefined) => id && !list.some((t) => t.id === id) && list.push({ id, title: label(id) });
      add(seed?.to);
      add(communityId());
      add(chartCommunity());
      for (const f of me()?.follows ?? []) if (f.kind === "ticker") add(f.id);
      add(GENERAL);
      return list;
    });
    const journal = seed?.journal;
    // Journal trades are self-reported: never an idea (the server keeps them out of track records).
    const types = journal ? TYPES.filter((t) => t === "analysis" || t === "postmortem") : TYPES;
    // Private (#436): an idea kept in this app, on the chart's symbol; the only kind without an account, and the
    // default on a symbol the Community holds no public posts on.
    const [privately, setPrivately] = createSignal(!journal && (!me() || (!seed && !publicSymbol(props.symbol))));
    const [type, setType] = createSignal<PostType>(seed?.type ?? (seed?.body ? "analysis" : "idea"));
    if (privately()) setType("idea");
    const choosePrivacy = (p: boolean) => {
      setPrivately(p);
      if (p) setType("idea");
    };
    const [amounts, setAmounts] = createSignal(false);
    const trades = () => (journal ? (amounts() ? journal.withAmounts : journal.table) : "");
    const [target, setTarget] = createSignal(seed?.to && targets().some((t) => t.id === seed.to) ? seed.to : targets()[0]?.id ?? GENERAL);
    const [title, setTitle] = createSignal(seed?.title ?? "");
    const [body, setBody] = createSignal(seed?.body ?? "");
    const f = createLevels();
    const [busy, setBusy] = createSignal(false);
    const [err, setErr] = createSignal<string | null>(null);
    // "Attach my chart": the active chart's picture and state, taken when ticked.
    const [attached, setAttached] = createSignal<ChartCapture | null>(null);
    const [preview, setPreview] = createSignal<string | null>(null);
    const [capturing, setCapturing] = createSignal(false);
    onCleanup(() => { const u = preview(); if (u) URL.revokeObjectURL(u); });
    const attach = async (on: boolean) => {
      const old = preview();
      if (old) URL.revokeObjectURL(old);
      setPreview(null);
      setAttached(null);
      if (!on) return;
      setCapturing(true);
      try {
        const c = await chartBridge()?.capture();
        if (!c) return setErr("No chart to attach: open a chart first.");
        setAttached(c);
        setPreview(URL.createObjectURL(c.image));
        // A post about the chart goes to its ticker by default.
        const ticker = tickerCommunityId(c.chart.symbol);
        if (ticker && !seed?.to && targets().some((t) => t.id === ticker)) setTarget(ticker);
      } catch (e) {
        setErr(errorText(e));
      } finally {
        setCapturing(false);
      }
    };
    // "Share to Community" asked for the chart: attached at once.
    if (seed?.attach) queueMicrotask(() => void attach(true));
    const isIdea = () => type() === "idea";
    // A public idea on a listing the hub does not price (hub REQ-COM-023): the author states the price now, filled
    // with the listing's last daily close when the app has its bars (REQ-COMC-020).
    const ideaTicker = () => (target().startsWith("t:") ? target().slice(2) : null);
    const statesPrice = () => !privately() && isIdea() && !!ideaTicker() && !hubPricesTicker(ideaTicker()!);
    const [priceNow, setPriceNow] = createSignal("");
    createEffect(on(() => (statesPrice() ? ideaTicker() : null), (ticker) => {
      setPriceNow("");
      if (ticker) void lastDailyClose(ticker).then((c) => { if (c != null && ideaTicker() === ticker && !priceNow()) setPriceNow(String(c)); }, () => {});
    }));
    const ready = () =>
      title().trim().length >= 3 &&
      (privately() ? !!props.symbol && f.ready() : !!target() && (!isIdea() || (target() !== GENERAL && f.ready())));
    /** The server refused a public idea: it can be kept as a private one instead. */
    const [refused, setRefused] = createSignal(false);
    const savePrivately = async () => {
      setBusy(true);
      setErr(null);
      try {
        const idea = await createPrivateIdea({ symbol: props.symbol!, title: title(), body: body(), chart: attached()?.chart ?? null, idea: f.value() });
        setView({ kind: "private", id: idea.id });
      } catch (e) {
        setErr(errorText(e));
      } finally {
        setBusy(false);
      }
    };
    const submit = async () => {
      if (privately()) return savePrivately();
      setBusy(true);
      setErr(null);
      setRefused(false);
      try {
        const stated = statesPrice() ? Number(priceNow().trim() || NaN) : undefined;
        const wrongPrice = stated === undefined ? null : statedPriceError(stated);
        if (wrongPrice) throw new Error(wrongPrice);
        const a = attached();
        const attachment = a ? { chart: a.chart, ...(await pictureUpload(a.image)) } : null;
        const l = { ...f.value(), ref_price: stated };
        const r = await (api.createPost(target(), {
            type: type(),
            title: title(),
            body: journal ? `${trades()}\n\n${body()}`.trim() : body(),
            idea: isIdea() ? l : undefined,
            attach: attachment,
            origin: journal ? "journal" : undefined,
          }));
        if (source() !== "chart" || target() !== chartCommunity()) setSource(target());
        // Shared from the script editor: the script can update this post later.
        if (seed?.script) tieSharedPost(seed.script, r.post);
        void reload();
        setView({ kind: "post", id: r.post.id });
      } catch (e) {
        setErr(isIdea() && ideaTicker() ? ideaErrorText(e, ideaTicker()!) : errorText(e));
        setRefused(isIdea() && !!props.symbol);
      } finally {
        setBusy(false);
      }
    };
    return (
      <div class="cm-post-view">
        <div class="cm-subheader">
          <IconButton aria-label="Back" onClick={() => setView({ kind: "list" })}><Icon name="community-back" size={28} class="ot-flip-rtl" /></IconButton>
          <span class="cm-subheader-title is-static">New post</span>
        </div>
        <div class="cm-scroll cm-composer">
          <Show when={!journal}>
            {/* Public needs a member and a symbol with a community (REQ-COMC-005.A2); community off, Private only. */}
            <Show
              when={me() && (seed || chartCommunity())}
              fallback={
                <div class="cm-muted cm-hint">
                  <PrivateBadge /> <span>An idea kept on this computer only.</span>{" "}
                  <Show when={COMMUNITY_ENABLED && !me()}>
                    <button type="button" class="cm-community-link is-small" onClick={needSignIn}>Sign in to post publicly</button>
                  </Show>
                </div>
              }
            >
              <label class="cm-label">Privacy</label>
              <SegmentedControl items={[{ id: "public" as const, label: "Public" }, { id: "private" as const, label: "Private" }]} value={privately() ? "private" : "public"} onChange={(v) => choosePrivacy(v === "private")} ariaLabel="Privacy" />
              <div class="cm-muted cm-hint">
                {privately() ? "Kept on this computer only, never posted: an idea on any symbol, seen by you alone." : "Posted to the Community: everyone can read it, and an idea goes in your public record."}
              </div>
            </Show>
          </Show>
          <Show
            when={!privately()}
            fallback={
              <>
                <label class="cm-label">Symbol</label>
                <Show when={props.symbol} fallback={<div class="cm-muted cm-hint">Open a chart: a private idea is on the chart's symbol.</div>}>
                  <div class="cm-input is-static" data-no-translate>{props.symbol}</div>
                </Show>
              </>
            }
          >
            <label class="cm-label">Kind of post</label>
            <SegmentedControl items={types.map((t) => ({ id: t, label: TYPE_LABEL[t] }))} value={type()} onChange={setType} ariaLabel="Kind of post" />
            <label class="cm-label">Ticker</label>
            <SelectControl
              class="cm-select"
              value={target()}
              options={targets().map((t) => t.id)}
              data
              labelOf={(v) => (v === GENERAL ? translate("General") : (targets().find((t) => t.id === v)?.title ?? v))}
              onPick={setTarget}
            />
          </Show>
          <label class="cm-label">Title</label>
          <input class="cm-input" maxLength={300} placeholder={isIdea() ? "State the setup, not the hype" : ""} value={title()} onInput={(e) => setTitle(e.currentTarget.value)} />
          <Show when={isIdea()}>
            <Show when={!privately() && target() === GENERAL}><div class="cm-muted cm-hint">An idea is on a ticker: pick one above.</div></Show>
            <LevelsForm f={f} label={privately() ? "Levels" : "Levels, locked once posted"} />
            <Show when={statesPrice()}>
              <label class="cm-label">Price now</label>
              <input class="cm-input" inputMode="decimal" aria-label="Price now" value={priceNow()} onInput={(e) => setPriceNow(e.currentTarget.value)} />
              <div class="cm-muted cm-hint">The hub has no price for this listing: the idea shows the price you state, and it is not tracked.</div>
            </Show>
            <Show when={!statesPrice()}>
              <div class="cm-muted cm-hint">
                {privately()
                  ? "Tracked against the symbol's daily bars. The levels can change until the entry triggers."
                  : "Tracked against the price and added to your public record whatever the outcome. You can add updates, not move levels."}
              </div>
            </Show>
          </Show>
          <Show when={journal}>
            <label class="cm-label">Trades</label>
            <MarkdownBody class="cm-journal-trades" text={trades()} />
            <label class="cm-radio cm-attach">
              <input type="checkbox" checked={amounts()} onChange={(e) => setAmounts(e.currentTarget.checked)} />
              <span>Include amounts (quantity, P&L and fees)</span>
            </label>
            <div class="cm-muted cm-hint">From journal, self-reported: the post says so, and it never counts in your track record. Your notes stay in the journal.</div>
          </Show>
          <label class="cm-label">{isIdea() ? "Thesis, trigger and risk" : journal ? "Your text, under the trades" : "Text"}</label>
          <textarea class="cm-textarea is-tall" maxLength={20000} value={body()} onInput={(e) => setBody(e.currentTarget.value)} />
          <div class="cm-muted cm-hint">Markdown: **bold**, *italic*, [link](https://…), - lists, &gt; quotes.</div>
          <Show when={chartBridge()}>
            <label class="cm-radio cm-attach">
              <input type="checkbox" checked={!!attached()} disabled={capturing()} onChange={(e) => void attach(e.currentTarget.checked)} />
              <span>{privately() ? "Attach my chart (symbol, interval and drawings)" : "Attach my chart (picture, symbol, interval and drawings)"}</span>
            </label>
            <Show when={preview()}>
              <Show when={!privately()}><img class="cm-chart-img" src={preview()!} alt="Attached chart" /></Show>
              <div class="cm-muted cm-hint">
                {attached()!.chart.symbol} · {shortIntervalLabel(attached()!.chart.interval)} · {translatePlural(attached()!.chart.drawings.length, { one: "{0} drawing", other: "{0} drawings" }, attached()!.chart.drawings.length)}
              </div>
            </Show>
          </Show>
          <ErrorBanner text={err()} />
          <Show when={refused() && !privately()}>
            <div class="cm-form-actions">
              <button type="button" class="cm-btn" disabled={busy() || !f.ready()} onClick={() => { choosePrivacy(true); void savePrivately(); }}>Save as a private idea</button>
            </div>
          </Show>
          <div class="cm-form-actions">
            <button type="button" class="cm-btn" onClick={() => setView({ kind: "list" })}>Cancel</button>
            <button type="button" class="cm-btn is-primary" data-i18n-sense="action" disabled={busy() || !ready()} onClick={submit}>{privately() ? "Save private idea" : isIdea() ? "Post idea" : "Post"}</button>
          </div>
          <Show when={!privately()}>
            <div class="cm-disclaimer">
              <span>{disclaimerText}</span>{" "}
              <Show when={RULES_URL} fallback="Promotion, coordinated buying and undisclosed positions are removed.">
                Promotion, coordinated buying and undisclosed positions are removed: read the <ExternalLink href={RULES_URL!}>community guidelines</ExternalLink>.
              </Show>
            </div>
          </Show>
        </div>
      </div>
    );
  };

  return (
    <aside class="ot-rail-panel cm-panel" aria-label="Community">
      <div ref={headerRef} class="cm-header-wrap">
        <PanelHeader
          left={
            <button type="button" class="cm-source" aria-haspopup="menu" aria-expanded={pickerOpen()} onClick={() => { setMenuOpen(false); setPickerOpen((o) => !o); }}>
              <span class="cm-source-label">{sourceLabel()}</span>
              <Icon name="community-caret" size={18} />
            </button>
          }
          right={
            <>
              <IconButton aria-label="New post" title="New post" onClick={() => setView({ kind: "compose" })}>
                <Icon name="community-new" size={28} />
              </IconButton>
              <IconButton aria-label="More" title="More" onClick={() => { setPickerOpen(false); setMenuOpen((o) => !o); }}>
                <Icon name="community-more" size={28} />
              </IconButton>
            </>
          }
        />
        <Show when={pickerOpen()}><Picker /></Show>
        <Show when={menuOpen()}><Menu /></Show>
      </div>
      <Switch>
        <Match when={view().kind === "list"}><ListView /></Match>
        <Match when={view().kind === "post" && (view() as { id: string }).id}>
          {(id) => (
            <PostView
              postId={id()}
              openChart={(view() as { openChart?: boolean }).openChart}
              onBack={() => setView({ kind: "list" })}
              onOpenCommunity={choose}
              onNeedSignIn={needSignIn}
              onChanged={() => { void reload(); void refetchInfo(); }}
              onEdit={(post) => setView({ kind: "edit", post })}
            />
          )}
        </Match>
        <Match when={view().kind === "edit" ? (view() as Extract<View, { kind: "edit" }>) : null}>
          {(v) => (
            <PostEditor
              post={v().post}
              body={v().body}
              script={v().script ? loadScript(v().script!)?.name : undefined}
              onDone={(saved) => {
                const script = v().script;
                setView({ kind: "post", id: v().post.id });
                if (!saved) return;
                if (script) tieSharedPost(script, saved);
                void reload();
              }}
            />
          )}
        </Match>
        {/* Keyed: a share asked while the composer is open starts a new post with its own content. */}
        <Match when={view().kind === "compose" ? view() : null} keyed><Composer /></Match>
        <Match when={view().kind === "private" && (view() as { id: string }).id}>
          {(id) => <PrivateIdeaView id={id()} onBack={() => setView({ kind: "list" })} onDeleted={() => setView({ kind: "list" })} />}
        </Match>
        <Match when={view().kind === "queue"}>
          <ModQueue onBack={() => setView({ kind: "list" })} onOpenPost={(id) => id && setView({ kind: "post", id })} />
        </Match>
        <Match when={view().kind === "account"}><AccountView onBack={() => setView({ kind: "list" })} /></Match>
        <Match when={view().kind === "notifications"}>
          <NotificationsView onBack={() => setView({ kind: "list" })} onOpenPost={(id) => setView({ kind: "post", id })} />
        </Match>
        <Match when={view().kind === "about" && info()}>
          <AboutView community={info()!} onBack={() => setView({ kind: "list" })} onOpenPost={(id) => setView({ kind: "post", id })} />
        </Match>
        <Match when={view().kind === "signin"}>
          <div class="cm-post-view">
            <div class="cm-subheader">
              <IconButton aria-label="Back" onClick={() => setView(afterSignIn)}><Icon name="community-back" size={28} class="ot-flip-rtl" /></IconButton>
            </div>
            <div class="cm-scroll">
              <SignInBox
                error={error()}
                onError={setError}
                onSignedIn={() => {
                  setView(afterSignIn);
                  if (pendingSnapshot) {
                    pendingSnapshot = false;
                    void sendSnapshot();
                  }
                }}
              />
            </div>
          </div>
        </Match>
      </Switch>
    </aside>
  );
}
