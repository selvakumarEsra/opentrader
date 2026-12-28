/*
 * Settings > Sync: the account sync of this computer (data/cloud-sync, specs/account-sync.md): the hub sign-in it
 * runs under, the switch, what it is doing (REQ-ASYNC-014), the keys too large to sync, this computer's name, the
 * account's computers, and the deletion of the account's copy (REQ-ASYNC-012).
 */
import { createSignal, For, Match, Show, Switch } from "solid-js";
import { CheckField } from "../../../components/form";
import { deleteAccountCopy, setSyncEnabled, syncNeedsSignIn, syncNow, syncOn, syncStatus, syncTooLarge, syncWindow } from "../../../data/cloud-sync";
import { renameThisDevice, syncDevices, thisDevice } from "../../../data/cloud-sync/device";
import { hubAddressOk } from "../../../data/company-page";
import { HUB_CANCELLED, hubSession, hubSignIn, hubSigningIn, initHubSession, isHubWeb } from "../../../data/hub/session";
import { dateText } from "../../../i18n/format";
import { formatted, translate, translatePlural, translateWith } from "../../../i18n/translator";
import { signOutFromHub } from "../../shell/hub-sign-out";
import { ConfirmButton, Section } from "./parts";
import { settings } from "./store";

// The month in letters: a date in figures reads two ways in English.
const timeOf = (ms: number): string => dateText(ms, { day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
const dayOf = (ms: number): string => dateText(ms, { day: "numeric", month: "short", year: "numeric" });

/** The status line: the app's messages translated, the hub's as the hub wrote them. */
function statusLine(): string {
  const s = syncStatus();
  switch (s.kind) {
    case "off": return translateWith("Sync is off on this computer.");
    case "signed-out": return translateWith("Signed out.");
    case "starting": return translateWith("Starting…");
    case "choosing": return translateWith("Waiting for your answer.");
    case "syncing": return translateWith("Syncing…");
    case "ok": return translateWith("Up to date. Last synced on {0}.", timeOf(s.at));
    case "error": return s.at ? translateWith("{0} Last synced on {1}.", translate(s.message), timeOf(s.at)) : translate(s.message);
  }
}

function SignIn() {
  const [error, setError] = createSignal<string | null>(null);
  const addressSet = () => isHubWeb() || hubAddressOk(settings.hubAddress);
  const go = () => {
    setError(null);
    hubSignIn().catch((e: unknown) => {
      const m = e instanceof Error ? e.message : String(e);
      if (m !== HUB_CANCELLED) setError(m);
    });
  };
  return (
    <>
      <div class="app-settings-note app-settings-sync-note">
        Sign in to your market data hub to keep your settings, watchlists, layouts, drawings, scripts and alerts on your hub account. You find
        them on every computer and browser where you sign in.
      </div>
      <Show
        when={addressSet()}
        fallback={<div class="app-settings-note app-settings-sync-note" data-name="sync-address-needed">Set the market data hub address in Settings &gt; Market data hub first.</div>}
      >
        <div class="app-settings-action-row">
          <button type="button" class="app-settings-btn" data-name="sync-sign-in" onClick={go}>Sign in</button>
          <Show when={hubSigningIn()}>
            <span class="app-settings-action-label">Continue in your browser.</span>
          </Show>
        </div>
      </Show>
      <Show when={error()}>{(e) => <span class="app-settings-field-error">{e()}</span>}</Show>
    </>
  );
}

function Devices() {
  const [name, setName] = createSignal(thisDevice().name);
  const others = () =>
    Object.entries(syncDevices())
      .filter(([id]) => id !== thisDevice().id)
      .sort((a, b) => b[1].seen - a[1].seen);
  const save = () => {
    if (name().trim() && name().trim() !== thisDevice().name) renameThisDevice(name());
    setName(thisDevice().name);
  };
  return (
    <Section label="THIS COMPUTER">
      <div class="app-settings-field">
        <span class="app-settings-field-label">Name</span>
        <input
          class="app-settings-input"
          data-name="sync-device-name"
          maxLength={60}
          value={name()}
          onInput={(e) => setName(e.currentTarget.value)}
          onBlur={save}
          onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
        />
        <div class="app-settings-note app-settings-sync-note">Shown on your other computers, for example on the alerts that run here.</div>
      </div>
      <Show when={others().length}>
        <div class="app-settings-field">
          <span class="app-settings-field-label">Other computers of the account</span>
          <For each={others()}>
            {([, d]) => (
              <div class="app-settings-sync-device">
                <span data-no-translate>{d.name}</span>
                <span class="app-settings-sync-device-seen">{translateWith("Last synced on {0}", dayOf(d.seen))}</span>
              </div>
            )}
          </For>
        </div>
      </Show>
    </Section>
  );
}

export function SyncTab() {
  void initHubSession().catch(() => {});
  const [error, setError] = createSignal<string | null>(null);
  const [deleted, setDeleted] = createSignal(false);
  const who = () => {
    const s = hubSession();
    return s.name && s.email ? `${s.name} (${s.email})` : (s.email ?? s.name ?? "");
  };
  const remove = () => {
    setError(null);
    deleteAccountCopy().then(() => setDeleted(true), (e: unknown) => setError(e instanceof Error ? e.message : String(e)));
  };
  const resignIn = () => void hubSignIn().catch(() => {});
  return (
    <Show
      when={syncWindow() !== false}
      fallback={
        <Section label="ACCOUNT SYNC">
          <div class="app-settings-note app-settings-sync-note">
            {"__TAURI_INTERNALS__" in window
              ? "Sync runs in the main window. Open its settings to manage it."
              : "Sync runs in another tab of this browser. Open its settings to manage it."}
          </div>
        </Section>
      }
    >
      <Section label="ACCOUNT SYNC">
        <Show when={hubSession().signedIn} fallback={<SignIn />}>
          <div class="app-settings-action-row">
            <span class="app-settings-action-label" data-name="sync-account">{translateWith("Signed in as {0}", who())}</span>
            <button type="button" class="app-settings-btn" data-name="sync-sign-out" onClick={() => void signOutFromHub()}>Sign out</button>
          </div>
          <CheckField variant="settings" label="Sync this computer with my account" checked={syncOn()} onChange={() => setSyncEnabled(!syncOn())} />
          <div class="app-settings-note">
            Your settings, watchlists, layouts, drawings, scripts and alerts are kept on your hub account and are the same on every computer and
            browser that syncs. Panel sizes, sounds and trading settings follow too. Your windows and their tabs, plugins, webhook addresses,
            imported files, the download folder and the hub address stay on each computer.
          </div>
          <Show when={syncOn()}>
            <div class="app-settings-action-row app-settings-sync-status">
              <span class="app-settings-action-label" classList={{ "is-error": syncStatus().kind === "error" }} data-name="sync-status">
                {formatted(statusLine())}
              </span>
              <Switch>
                <Match when={syncNeedsSignIn()}>
                  <button type="button" class="app-settings-btn" data-name="sync-sign-in-again" onClick={resignIn}>Sign in again</button>
                </Match>
                <Match when={true}>
                  <button type="button" class="app-settings-btn" data-name="sync-now" disabled={syncStatus().kind === "syncing" || syncStatus().kind === "choosing"} onClick={syncNow}>
                    Sync now
                  </button>
                </Match>
              </Switch>
            </div>
            <Show when={syncTooLarge().length}>
              <div class="app-settings-field-error" data-name="sync-too-large">
                {translatePlural(syncTooLarge().length, {
                  one: "{0} item is too large to sync (over 2 MB): it stays on this computer.",
                  other: "{0} items are too large to sync (over 2 MB each): they stay on this computer.",
                })}
              </div>
              <ul class="app-settings-sync-too-large">
                <For each={syncTooLarge()}>{(k) => <li data-no-translate>{k}</li>}</For>
              </ul>
            </Show>
          </Show>
        </Show>
      </Section>
      <Show when={hubSession().signedIn && syncOn()}>
        <Devices />
      </Show>
      <Show when={hubSession().signedIn}>
        <Section label="THE ACCOUNT'S COPY">
          <div class="app-settings-action-row">
            <span class="app-settings-action-label">Delete what the account keeps</span>
            <Show when={!deleted()} fallback={<button type="button" class="app-settings-btn" disabled>Deleted</button>}>
              <ConfirmButton label="Delete" confirmLabel="Confirm delete" onConfirm={remove} />
            </Show>
          </div>
          <div class="app-settings-note app-settings-sync-note">
            Each computer keeps what it has and stops syncing. Turn sync on again to start a new copy.
          </div>
          <Show when={error()}>{(e) => <span class="app-settings-field-error">{e()}</span>}</Show>
        </Section>
      </Show>
    </Show>
  );
}
