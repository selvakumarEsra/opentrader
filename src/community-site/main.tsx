/*
 * OpenTrader Community website, served by the owner's market data hub under `<hub>/community` (REQ-COMC-004): a community
 * that informs, then lets you go. Every post declares a type; ideas carry
 * levels and settle against price, so authors build a track record, not a
 * following; readers say why a post was useful instead of voting. The home
 * feed starts at the last visit and ends when you're caught up.
 *
 * The hub's members only: the site signs in on the portal's own page and its requests carry the portal's session
 * cookie (no hub token in the page). The desktop app's Community panel
 * is the other, compact design of the same content; the account, the
 * notifications and the moderation queue reuse its views, restyled here.
 */
import { render } from "solid-js/web";
import { For, Match, Show, Switch, createEffect, createResource, createSignal } from "solid-js";
import { hydrateKv } from "../data/kv";
import { api } from "../data/community/api";
import { access, initSession, me, ready } from "../data/community/session";
import { startNotifications } from "../data/community/notifications";
import { ModQueue } from "../window/right-rail/community/ModQueue";
import { AboutView, AccountView, NotificationsView } from "../window/right-rail/community/MoreViews";
import { SignInBox } from "../community-shared/parts";
import { TopBar } from "./TopBar";
import { Home } from "./Home";
import { PostPage } from "./PostPage";
import { Compose } from "./Compose";
import { EditPost } from "./EditPost";
import { GeneralPage, TickerPage } from "./TickerPage";
import { BacktestsPage } from "./Backtest";
import { AnnouncementsPage } from "./Announcements";
import { SearchPage } from "./SearchPage";
import { ProfilePage } from "./ProfilePage";
import { TickersPage } from "./TickersPage";
import { SuggestCompose, SuggestionsPage } from "./SuggestionsPage";
import { go, siteHref, navigate, route, type Route } from "./router";
import { communityHref } from "./ui";
import "./site.css";

/** Footer links the fork's build sets (REQ-COMC-001); one not set is not shown. */
const envUrl = (v: unknown): string | null => (typeof v === "string" && /^https?:\/\//.test(v.trim()) ? v.trim() : null);
const FOOTER = [
  { label: "Guidelines", url: envUrl(import.meta.env.VITE_COMMUNITY_RULES_URL) },
  { label: "Terms", url: envUrl(import.meta.env.VITE_COMMUNITY_TERMS_URL) },
  { label: "Privacy", url: envUrl(import.meta.env.VITE_COMMUNITY_PRIVACY_URL) },
  { label: "Get the app", url: envUrl(import.meta.env.VITE_APP_DOWNLOAD_URL) },
].filter((l): l is { label: string; url: string } => !!l.url);

const TITLES: Partial<Record<Route["page"], string>> = {
  home: "OpenTrader Community",
  tickers: "Tickers · OpenTrader Community",
  suggestions: "Suggestions · OpenTrader Community",
  suggest: "Suggest a feature · OpenTrader Community",
  submit: "New post · OpenTrader Community",
  edit: "Edit post · OpenTrader Community",
  notifications: "Notifications · OpenTrader Community",
  account: "Account · OpenTrader Community",
  queue: "Moderation queue · OpenTrader Community",
  signin: "Sign in · OpenTrader Community",
  notfound: "Page not found · OpenTrader Community",
};

function back(): void {
  if (history.length > 1) history.back();
  else navigate("/");
}

/** The prompt shown instead of a page while signed out (REQ-COMC-004.A4, A5). */
function SignInGate() {
  const [error, setError] = createSignal<string | null>(null);
  return (
    <section class="cs-signin">
      <SignInBox error={error()} onError={setError} onSignedIn={() => {}} />
    </section>
  );
}

/** Sign in: the portal's own sign-in page, which comes back here; then on to `next` (REQ-COMC-004.A2). */
function SignInPage(props: { next: string }) {
  const [error, setError] = createSignal<string | null>(null);
  createEffect(() => {
    if (ready() && me()) navigate(props.next.startsWith("/") ? props.next : "/", { replace: true });
  });
  return (
    <section class="cs-signin">
      <Show when={ready()} fallback={<p class="cs-loading">Loading…</p>}>
        <SignInBox error={error()} onError={setError} onSignedIn={() => navigate(props.next)} />
      </Show>
    </section>
  );
}

function AboutPage(props: { id: string }) {
  const [community] = createResource(() => [props.id, me()?.user.name ?? ""] as const, ([id]) => api.community(id).then((r) => r.community));
  return (
    <Show when={community()} fallback={<p class="cs-loading">Loading…</p>}>
      <div class="cs-panel-page">
        <AboutView community={community()!} onBack={() => navigate(communityHref(props.id))} onOpenPost={(id) => navigate(`/p/${id}`)} />
      </div>
    </Show>
  );
}

/** The panel's views (account, notifications, moderation, contact), in a narrow column. */
function Narrow(props: { children: any }) {
  return <main id="cs-main" class="cs-narrow">{props.children}</main>;
}

function Site() {
  void initSession().then(startNotifications);
  const r = route;
  const syncTitle = () => {
    const t = TITLES[r().page];
    if (t) document.title = t;
    return null;
  };
  return (
    <div class="cs-site">
      <a class="cs-skip" href="#cs-main">Skip to the content</a>
      <Show when={r().page !== "submit"}><TopBar /></Show>
      {syncTitle()}
      <div class="cs-frame">
        {/* Anonymous reads are off on the hub (REQ-COMC-004.A4): signed out, or once the portal session has ended, a
            page shows the sign-in prompt and nothing of the community. */}
        <Show when={ready() || r().page === "notfound"} fallback={<p class="cs-loading">Loading…</p>}>
          <Show when={access() === "member" || r().page === "signin" || r().page === "notfound"} fallback={<Narrow><SignInGate /></Narrow>}>
            <Switch>
              <Match when={r().page === "home"}><Home /></Match>
              <Match when={r().page === "ticker" && (r() as { ticker: string }).ticker}>{(t) => <TickerPage ticker={t()} />}</Match>
              <Match when={r().page === "general"}><GeneralPage /></Match>
              <Match when={r().page === "backtests"}><BacktestsPage /></Match>
              <Match when={r().page === "announcements"}><AnnouncementsPage /></Match>
              <Match when={r().page === "post" && (r() as { id: string }).id}>{(id) => <PostPage id={id()} />}</Match>
              <Match when={r().page === "edit" && (r() as { id: string }).id}>{(id) => <EditPost id={id()} />}</Match>
              <Match when={r().page === "submit" && (r() as Extract<Route, { page: "submit" }>)}>{(s) => <Compose to={s().to} type={s().type} />}</Match>
              <Match when={r().page === "search"}><SearchPage q={(r() as { q: string }).q} /></Match>
              <Match when={r().page === "user" && (r() as { name: string }).name}>{(n) => <ProfilePage name={n()} />}</Match>
              <Match when={r().page === "tickers"}><TickersPage /></Match>
              <Match when={r().page === "suggestions"}><SuggestionsPage /></Match>
              <Match when={r().page === "suggest"}><SuggestCompose /></Match>
              <Match when={r().page === "about" && (r() as { community: string }).community}>{(id) => <Narrow><AboutPage id={id()} /></Narrow>}</Match>
              <Match when={r().page === "notifications"}>
                <Narrow><div class="cs-panel-page"><NotificationsView onBack={back} onOpenPost={(id) => navigate(`/p/${id}`)} /></div></Narrow>
              </Match>
              <Match when={r().page === "account"}><Narrow><div class="cs-panel-page"><AccountView onBack={() => navigate("/")} /></div></Narrow></Match>
              <Match when={r().page === "queue"}>
                <Narrow><div class="cs-panel-page"><ModQueue onBack={back} onOpenPost={(id) => id && navigate(`/p/${id}`)} /></div></Narrow>
              </Match>
              <Match when={r().page === "signin" && (r() as { next: string }).next}>{(next) => <Narrow><SignInPage next={next()} /></Narrow>}</Match>
              <Match when={r().page === "notfound"}>
                <Narrow><p class="cs-page-msg">This page doesn't exist. <a href={siteHref("/")} onClick={go("/")}>Back to the community</a>.</p></Narrow>
              </Match>
            </Switch>
          </Show>
        </Show>
      </div>
      <footer class="cs-foot">
        <For each={FOOTER}>{(l) => <a href={l.url}>{l.label}</a>}</For>
        <span>Posts are members' opinions, not financial advice.</span>
      </footer>
    </div>
  );
}

// The hub writes the page's title and description only (anonymous reads are off): the live page replaces the rest.
void hydrateKv().finally(() => {
  const root = document.getElementById("root")!;
  root.textContent = "";
  render(() => <Site />, root);
});
