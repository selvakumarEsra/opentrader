/*
 * Settings > Company data, apart from its markup (CompanyDataTab.tsx): the hub's URL, a token field that is only ever
 * what the user is typing (a saved token is never read back), Save and Test, and the line saying how it went.
 */
import { createSignal } from "solid-js";
import { hubErrorMessage, loadCompanyData, saveCompanyData, testCompanyData } from "./io";

export type CompanyDataStatus = { ok: boolean; text: string };

/** The tab's backend calls (io.ts), replaceable in tests. */
export type CompanyDataIo = {
  load: typeof loadCompanyData;
  save: typeof saveCompanyData;
  test: typeof testCompanyData;
};

const IO: CompanyDataIo = { load: loadCompanyData, save: saveCompanyData, test: testCompanyData };

const STATUS_TEXT = {
  notStored: "The token can't be stored securely on this system.",
  notSaved: "The settings could not be saved.",
  saved: "Saved.",
  connected: "Connected to the hub.",
};

/** Call inside a component (or a root): its signals live as long as it does. */
export function createCompanyDataForm(io: CompanyDataIo = IO) {
  const [baseUrl, setBaseUrl] = createSignal("");
  const [token, setToken] = createSignal("");
  const [hasToken, setHasToken] = createSignal(false);
  const [status, setStatus] = createSignal<CompanyDataStatus | null>(null);
  const [busy, setBusy] = createSignal(false);

  const load = async () => {
    const s = await io.load();
    setBaseUrl(s.base_url);
    setHasToken(s.has_token);
  };

  /** Saves the URL and the typed token (none typed: the saved one stays); false when the token couldn't be stored. */
  const persist = async (): Promise<boolean> => {
    const typed = token().trim();
    const r = await io.save(baseUrl(), typed === "" ? null : typed);
    setToken("");
    if (r.settings) {
      setBaseUrl(r.settings.base_url);
      setHasToken(r.settings.has_token);
      return true;
    }
    if (r.notStored) setHasToken(false);
    setStatus({ ok: false, text: r.notStored ? STATUS_TEXT.notStored : STATUS_TEXT.notSaved });
    return false;
  };

  const run = async (fn: () => Promise<void>) => {
    if (busy()) return;
    setBusy(true);
    try {
      await fn();
    } finally {
      setBusy(false);
    }
  };

  const save = () =>
    run(async () => {
      if (await persist()) setStatus({ ok: true, text: STATUS_TEXT.saved });
    });

  /** Saves what is typed, then asks the hub once. */
  const test = () =>
    run(async () => {
      if (!(await persist())) return;
      const e = await io.test();
      setStatus(e ? { ok: false, text: hubErrorMessage(e) } : { ok: true, text: STATUS_TEXT.connected });
    });

  return { baseUrl, setBaseUrl, token, setToken, hasToken, status, busy, load, save, test };
}
