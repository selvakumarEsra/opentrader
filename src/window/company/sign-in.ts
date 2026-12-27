/*
 * The hub sign-in as the company page and the Markets list use it (specs/fundamentals-view.md REQ-FUND-VIEW-014).
 */
import { HUB_CANCELLED, hubSession, hubSignIn } from "../../data/hub/session";
import { setAppSettingsTab } from "../shell/app-dialogs";

/** Who is signed in to the hub, so a read follows sign-in, sign-out and a switch of account. */
export function sessionAccount(): string {
  const s = hubSession();
  return s.signedIn ? `${s.address ?? ""}|${s.userId ?? s.email ?? ""}` : "";
}

/** The `signed_out` state's Sign in. A refusal opens Settings > Market data hub, which says why; a cancel shows nothing. */
export function signIn(): void {
  void hubSignIn().catch((e: unknown) => {
    if (String(e instanceof Error ? e.message : e) !== HUB_CANCELLED) setAppSettingsTab("hub");
  });
}
