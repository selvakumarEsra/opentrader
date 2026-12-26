/*
 * Settings > Market data hub (specs/fundamentals-view.md REQ-FUND-VIEW-001): the owner's hub address and access
 * token, for the company page's fundamentals. The token goes to the OS keychain; the page sees only its last 4
 * characters.
 *
 * Account (specs/hub-sign-in.md): sign-in to the hub, whose session replaces the pasted token while signed in
 * (REQ-HSI-008), and what the hub granted (REQ-HSI-006). The browser version has no address and no pasted token:
 * its web server holds the session.
 */
import { createSignal, For, Match, Show, Switch } from "solid-js";
import { commands, type HubStatus } from "../../../bindings";
import { hubAddressOk } from "../../../data/company-page";
import { cancelHubSignIn, HUB_CANCELLED, hubAccountView, hubSession, hubSignIn, hubSigningIn, initHubSession, isHubWeb } from "../../../data/hub/session";
import { signOutFromHub } from "../../shell/hub-sign-out";
import { translateWith } from "../../../i18n/translator";
import { Section } from "./parts";
import { settings, setSettings } from "./store";

/** Sign in / out and the account (REQ-HSI-001, REQ-HSI-004, REQ-HSI-006). */
export function HubAccount() {
  const [error, setError] = createSignal<string | null>(null);
  void initHubSession().catch(() => {});
  const web = isHubWeb();
  const addressSet = () => web || hubAddressOk(settings.hubAddress);
  const signedIn = () => {
    const v = view();
    return v.kind === "signed-in" ? v : false;
  };
  const signIn = async () => {
    setError(null);
    try {
      await hubSignIn();
    } catch (e) {
      const m = e instanceof Error ? e.message : String(e);
      if (m !== HUB_CANCELLED) setError(m);
    }
  };
  const view = () => hubAccountView(hubSession(), addressSet());
  return (
    <Section label="ACCOUNT">
      <Switch>
        <Match when={view().kind === "address-needed"}>
          <span class="app-settings-note" data-name="hub-address-needed">Set the market data hub address to sign in.</span>
        </Match>
        <Match when={view().kind === "signed-out"}>
          <span class="app-settings-hub-row">
            <button type="button" class="app-settings-btn" data-name="hub-sign-in" onClick={() => void signIn()}>
              {hubSigningIn() ? "Sign in again" : "Sign in"}
            </button>
            <Show when={hubSigningIn()}>
              <span>Continue in your browser.</span>
              <button type="button" class="app-settings-btn" data-name="hub-sign-in-cancel" onClick={cancelHubSignIn}>Cancel</button>
            </Show>
          </span>
          <Show when={error() ?? hubSession().message}>{(m) => <span class="app-settings-field-error" data-name="hub-sign-in-error">{m()}</span>}</Show>
        </Match>
        <Match when={signedIn()}>
          {(v) => (
            <>
              <span class="app-settings-hub-row" data-name="hub-account">
                <span>{translateWith("Signed in as {0}", v().who)}</span>
                <button type="button" class="app-settings-btn" data-name="hub-sign-out" onClick={() => void signOutFromHub()}>Sign out</button>
              </span>
              <Show when={v().untilClose}>
                <span class="app-settings-note" data-name="hub-not-persisted">Signed in until the app closes</span>
              </Show>
              <ul class="app-settings-hub-scopes">
                <For each={v().features}>
                  {(f) => (
                    <li data-name={`hub-scope-${f.scope}`} data-granted={f.granted ? "yes" : "no"}>
                      <span>{f.label}</span>: <span>{f.granted ? "granted" : "ask your hub admin"}</span>
                    </li>
                  )}
                </For>
              </ul>
            </>
          )}
        </Match>
      </Switch>
    </Section>
  );
}

const TEST_TEXT: Record<string, string> = {
  ok: "Connected",
  token_rejected: "Token rejected",
  unreachable: "Hub not reachable",
  not_configured: "Set the address and the token first",
};

export function HubTab() {
  const [status, setStatus] = createSignal<HubStatus>({ tokenSet: false, hint: null });
  const [address, setAddress] = createSignal(settings.hubAddress);
  const [addressError, setAddressError] = createSignal(false);
  const [token, setToken] = createSignal("");
  const [replacing, setReplacing] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const [test, setTest] = createSignal<string | null>(null);
  void commands.hubStatus().then(setStatus);

  const saveAddress = () => {
    const a = address().trim();
    if (a !== "" && !hubAddressOk(a)) return setAddressError(true);
    setAddressError(false);
    setSettings("hubAddress", a.replace(/\/+$/, ""));
  };
  const saveToken = async () => {
    setError(null);
    const r = await commands.hubSetToken(token());
    if (r.status === "error") return setError(r.error);
    setStatus(r.data);
    setToken("");
    setReplacing(false);
  };
  const forget = async () => {
    setError(null);
    const r = await commands.hubForgetToken();
    if (r.status === "error") return setError(r.error);
    setStatus(r.data);
  };
  const runTest = async () => {
    setTest("…");
    setTest(await commands.hubTest(settings.hubAddress));
  };

  if (isHubWeb()) {
    return (
      <div class="app-settings-network app-settings-hub">
        <HubAccount />
      </div>
    );
  }
  return (
    <div class="app-settings-network app-settings-hub">
      <Section label="ADDRESS">
        <label class="app-settings-field">
          <span class="app-settings-field-label">Hub address</span>
          <input
            class="app-settings-input"
            type="url"
            data-name="hub-address"
            value={address()}
            onInput={(e) => setAddress(e.currentTarget.value)}
            onChange={saveAddress}
          />
          <Show when={addressError()}>
            <span class="app-settings-field-error">Hub address: use an https:// address (http:// only for this computer).</span>
          </Show>
        </label>
      </Section>
      <HubAccount />
      <Section label="ACCESS TOKEN">
        <Show
          when={status().tokenSet && !replacing()}
          fallback={
            <label class="app-settings-field">
              <span class="app-settings-field-label">Token with read access (used while signed out)</span>
              <span class="app-settings-hub-row">
                <input class="app-settings-input" type="password" autocomplete="off" data-name="hub-token" value={token()} onInput={(e) => setToken(e.currentTarget.value)} />
                <button type="button" class="app-settings-btn" disabled={!token().trim()} onClick={() => void saveToken()}>Save</button>
              </span>
            </label>
          }
        >
          <span class="app-settings-hub-row">
            <span>{translateWith("Token set, ending in {0}", status().hint ?? "")}</span>
            <button type="button" class="app-settings-btn" onClick={() => setReplacing(true)}>Replace</button>
            <button type="button" class="app-settings-btn" data-name="hub-forget" onClick={() => void forget()}>Forget</button>
          </span>
        </Show>
        <Show when={error()}>{(e) => <span class="app-settings-field-error" data-no-translate>{e()}</span>}</Show>
      </Section>
      <Section label="CONNECTION">
        <span class="app-settings-hub-row">
          <button type="button" class="app-settings-btn" data-name="hub-test" onClick={() => void runTest()}>Test</button>
          <Show when={test()}>{(t) => <span class={`app-settings-hub-test is-${t()}`}>{TEST_TEXT[t()] ?? t()}</span>}</Show>
        </span>
      </Section>
    </div>
  );
}
