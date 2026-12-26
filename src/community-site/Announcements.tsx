/*
 * Announcements: the project's news, newest first (new features, releases). Only the administrators and the project's
 * accounts post there (the server checks it); members reply under each one.
 */
import { Show, For, createEffect, createResource } from "solid-js";
import { ANNOUNCEMENTS, api } from "../data/community/api";
import { errorText } from "../community-shared/parts";
import { FeedItem } from "./Home";
import { BellButton } from "./Bell";
import { me } from "../data/community/session";
import { go, siteHref } from "./router";

/** Who may write an announcement: the hub's admins (REQ-COMC-016.A2); members see no button. */
export const canAnnounce = (role: string | undefined) => role === "admin";
const NEW_ANNOUNCEMENT = `/submit?to=${encodeURIComponent(ANNOUNCEMENTS)}`;

export function AnnouncementsPage() {
  createEffect(() => { document.title = "Announcements · OpenTrader Community"; });
  const [posts] = createResource(() => api.posts(ANNOUNCEMENTS, "new", 0).then((r) => r.posts));
  return (
    <>
      <div class="cs-tickerhead">
        <div>
          <h1 class="cs-tk is-big">Announcements</h1>
          <div class="cs-fog">New features and releases of OpenTrader, from the project.</div>
        </div>
        <Show when={canAnnounce(me()?.user.role)} fallback={<span />}>
          <a class="cs-btn is-primary" href={siteHref(NEW_ANNOUNCEMENT)} onClick={go(NEW_ANNOUNCEMENT)}>New announcement</a>
        </Show>
        <BellButton community={ANNOUNCEMENTS} />
      </div>
      <div>
        <main id="cs-main" class="cs-center is-wide">
          <Show when={!posts.error} fallback={<p class="cs-error">{errorText(posts.error)}</p>}>
            <Show when={posts()} fallback={<p class="cs-loading">Loading…</p>}>
              <For each={posts()!} fallback={<p class="cs-fog">No announcement yet.</p>}>{(p) => <FeedItem post={p} />}</For>
            </Show>
          </Show>
        </main>
      </div>
    </>
  );
}
