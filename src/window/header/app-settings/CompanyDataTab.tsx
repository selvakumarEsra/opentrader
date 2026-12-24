/*
 * Settings > Company data: the owner's market-data hub that serves the Company page's fundamentals (REQ-FUND-002).
 * The token field is write-only: a saved token stays in the system's credential store and is never shown or read
 * back; leaving the field empty keeps it. State and calls: company-data-form.ts.
 */
import { Show } from "solid-js";
import { createCompanyDataForm } from "./company-data-form";

export function CompanyDataSettings() {
  const form = createCompanyDataForm();
  void form.load();
  return (
    <div class="app-settings-network app-settings-company-data">
      <div class="app-settings-note app-settings-company-data-note">
        The Company page reads a stock's fundamentals from your market-data hub. The token is kept in the system's credential store.
      </div>
      <label class="app-settings-field">
        <span class="app-settings-field-label">Hub address</span>
        <input
          class="app-settings-input"
          type="url"
          autocomplete="off"
          placeholder="https://hub.example.com"
          data-no-translate
          value={form.baseUrl()}
          onInput={(e) => form.setBaseUrl(e.currentTarget.value)}
        />
      </label>
      <label class="app-settings-field">
        <span class="app-settings-field-label">API token</span>
        <input
          class="app-settings-input"
          type="password"
          autocomplete="off"
          placeholder={form.hasToken() ? "Saved" : ""}
          value={form.token()}
          onInput={(e) => form.setToken(e.currentTarget.value)}
        />
      </label>
      <div class="app-settings-company-data-actions">
        <button type="button" class="app-settings-btn" data-name="company-data-save" disabled={form.busy()} onClick={() => void form.save()}>
          Save
        </button>
        <button type="button" class="app-settings-btn" data-name="company-data-test" disabled={form.busy()} onClick={() => void form.test()}>
          Test
        </button>
      </div>
      <Show when={form.status()}>
        {(s) => (
          <span class={s().ok ? "app-settings-company-data-ok" : "app-settings-field-error"} role="status">
            {s().text}
          </span>
        )}
      </Show>
    </div>
  );
}
