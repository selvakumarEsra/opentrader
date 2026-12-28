/*
 * The Stock panel's news lines (REQ-STOCK-004): the newest headline of the symbol from the app's news feed, and up to
 * ten when expanded, each with its age. A click opens the article. Read when shown and every 5 minutes; nothing shows
 * when the symbol had no news in 7 days.
 */
import { For, Show, createEffect, createSignal, on, onCleanup } from "solid-js";
import { openUrl } from "@tauri-apps/plugin-opener";
import { getLatestNews, type NewsItem } from "../../../data/datafeed";
import { formatAgo } from "../../chart/news-lollipop";
import { serverNow } from "../../../data/server-clock";

export const NEWS_COUNT = 10;
export const NEWS_EVERY_MS = 5 * 60_000;
export const NEWS_MAX_AGE_MS = 7 * 86_400_000;

/** The headlines worth showing: the last 7 days', newest first. */
export function recentNews(list: NewsItem[], nowMs: number): NewsItem[] {
  return list
    .filter((n) => n.published != null && nowMs - n.published < NEWS_MAX_AGE_MS)
    .sort((a, b) => (b.published ?? 0) - (a.published ?? 0))
    .slice(0, NEWS_COUNT);
}

/** A live stream or a video: the play mark. */
export const isVideo = (n: NewsItem): boolean => /\b(live|livestream|video|webcast|recap)\b/i.test(n.title);

export function StockNews(props: { symbol: string }) {
  const [news, setNews] = createSignal<NewsItem[]>([]);
  const [open, setOpen] = createSignal(false);
  createEffect(
    on(
      () => props.symbol,
      (sym) => {
        setNews([]);
        setOpen(false);
        let alive = true;
        const load = () =>
          getLatestNews(sym, NEWS_COUNT)
            .then((list) => alive && setNews(recentNews(list, serverNow())))
            .catch(() => {});
        load();
        const timer = setInterval(load, NEWS_EVERY_MS);
        onCleanup(() => {
          alive = false;
          clearInterval(timer);
        });
      },
    ),
  );
  const shown = () => (open() ? news() : news().slice(0, 1));
  const go = (n: NewsItem) => n.url && void openUrl(n.url).catch((e) => console.warn("[stock] open article failed", e));

  return (
    <Show when={news().length > 0}>
      <div class="stock-news" data-testid="stock-news">
        <For each={shown()}>
          {(n, i) => (
            <div class="stock-news-row">
              <span class="stock-news-icon" aria-hidden="true">{isVideo(n) ? "▶" : "≡"}</span>
              <button type="button" class="stock-news-title" title={n.title} onClick={() => go(n)} disabled={!n.url}>
                {n.title}
              </button>
              <span class="stock-news-age">{n.published != null ? formatAgo(n.published, serverNow()) : ""}</span>
              <Show when={i() === 0 && news().length > 1}>
                <button type="button" class="stock-news-more" aria-expanded={open()} aria-label={open() ? "Show the newest headline only" : "Show more headlines"} onClick={() => setOpen((o) => !o)}>
                  {open() ? "︿" : "﹀"}
                </button>
              </Show>
            </div>
          )}
        </For>
      </div>
    </Show>
  );
}
