/*
 * Settings > Market data hub (specs/fundamentals-view.md REQ-FUND-VIEW-001): the owner's hub address and access
 * token, for the company page's fundamentals. The token goes to the OS keychain; the page sees only its last 4
 * characters.
 */
import { createSignal, Show } from "solid-js";
import { commands, type HubStatus } from "../../../bindings";
import { hubAddressOk } from "../../../data/company-page";
import { translateWith } from "../../../i18n/translator";
import { Section } from "./parts";
import { settings, setSettings } from "./store";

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
      <Section label="ACCESS TOKEN">
        <Show
          when={status().tokenSet && !replacing()}
          fallback={
            <label class="app-settings-field">
              <span class="app-settings-field-label">Token with read access</span>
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
