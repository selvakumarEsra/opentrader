/*
 * The Company page without a company: why (company-data.ts), and when the hub is not set up, a link to
 * Settings › Company data.
 */
import { Show } from "solid-js";
import type { HubError } from "../../bindings";
import { setAppSettingsTab } from "../shell/app-dialogs";
import { companyDataNotice } from "./company-data";

export function CompanyDataNotice(props: { error: HubError }) {
  const notice = () => companyDataNotice(props.error);
  return (
    <div class="company-data-notice" role="status">
      <p class="company-data-notice-message">{notice().message}</p>
      <Show when={notice().settingsTab}>
        {(tab) => (
          <button type="button" class="company-data-notice-link" data-name="company-data-settings" onClick={() => setAppSettingsTab(tab())}>
            Open Settings › Company data
          </button>
        )}
      </Show>
    </div>
  );
}
