/*
 * The hub's Sign out, wherever it is shown (Settings > Market data hub, Settings > Sync, the Community's menu and
 * Account view): one flow. In the browser version, when synced data is stored in the browser, it asks first, as
 * signing out removes the synced settings and work from the browser (specs/account-sync.md REQ-ASYNC-011,
 * specs/web-build.md REQ-WEBB-003.A5), and the page then reloads without them.
 */
import { showConfirm } from "../../components/Dialogs";
import { signOutOfHub } from "../../data/cloud-sync";
import { isHubWeb } from "../../data/hub/session";

const ask = (): Promise<boolean> =>
  new Promise((resolve) =>
    showConfirm({
      title: "Sign out",
      text: "Your synced settings and work are removed from this browser. They stay on your account and come back when you sign in again.",
      mainText: "Sign out",
      cancelText: "Cancel",
      intent: "danger",
      onConfirm: () => resolve(true),
      onCancel: () => resolve(false),
    }),
  );

/** Signs out of the hub; false when the user cancelled the confirmation. */
export async function signOutFromHub(): Promise<boolean> {
  const out = await signOutOfHub(ask);
  if (out && isHubWeb()) location.reload();
  return out;
}
