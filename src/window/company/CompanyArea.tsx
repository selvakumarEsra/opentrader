/*
 * The chart area or the Company page (REQ-FUND-001). The page lies over the drawing toolbar and the charts, which stay
 * mounted and laid out at their size, only invisible (so neither clickable nor focusable): no chart is resized to 0×0 or rebuilt, so ← Chart shows them
 * exactly as they were — the same panes, the same active pane, the same views.
 */
import { Show, type JSX } from "solid-js";
import { closeCompany, companyStore } from "../../data/company-store";
import { CompanyPage } from "./CompanyPage";

export function CompanyArea(props: { children: JSX.Element }): JSX.Element {
  return (
    <div class="company-area">
      <div class="company-charts" style={{ visibility: companyStore.open() ? "hidden" : "visible" }}>
        {props.children}
      </div>
      <Show when={companyStore.open()}>
        <CompanyPage symbol={companyStore.symbol()} load={companyStore.load()} onBack={closeCompany} />
      </Show>
    </div>
  );
}
