/*
 * The market data hub's account sync (market-data-hub webapp/internal/portal/sync.go, SYNC-DOC) in memory, for the
 * sync client's tests: the same routes, answers and refusals, on the wire the app reads.
 *
 *   GET    /app/v1/sync?since=N  {rev, epoch, items: [{key, rev, value|null}], more}  (pages of `pageSize` items)
 *   POST   /app/v1/sync          {since, epoch, changes} → {rev, epoch, caught_up}; 409 {epoch} (copy deleted) or
 *                                {behind: true, rev, items}; 413 more than 200 keys or a full account; 429 daily writes
 *   DELETE /app/v1/sync          {rev, epoch}: the copy is wiped, the epoch moves
 *   GET    /app/v1/sync/state    {rev, epoch}
 * Errors are {code, error, ref}: 401 UNAUTHORIZED (+ reason), 403 NOT_ENTITLED without `sync:rw`.
 */
export type HubAnswer = { status: number; body: string; retryAfter: string | null };
type Doc = { rev: number; value: string | null };
type Account = { rev: number; epoch: number; docs: Map<string, Doc>; writes: number };

const CODES: Record<number, string> = {
  400: "BAD_REQUEST", 401: "UNAUTHORIZED", 403: "NOT_ENTITLED", 404: "NOT_FOUND", 409: "CONFLICT", 413: "TOO_LARGE", 429: "RATE_LIMITED",
  500: "INTERNAL", 503: "UNAVAILABLE",
};

export function fakeHub(opts: { pageSize?: number; quotaWrites?: number; quotaBytes?: number } = {}) {
  const pageSize = opts.pageSize ?? 500;
  const accounts = new Map<string, Account>();
  const tokens = new Map<string, { user: string; scopes: string[]; expired?: boolean }>();
  /** Every request: method, path and Authorization. */
  const log: { method: string; path: string; auth: string | null; body: unknown; at: number }[] = [];
  /** Answers given instead of the next requests' of that method (a 503, a 429…), first in first out. */
  const forced: { method: string; answer: HubAnswer }[] = [];
  let down = false;

  const account = (user: string): Account => {
    let a = accounts.get(user);
    if (!a) accounts.set(user, (a = { rev: 0, epoch: 0, docs: new Map(), writes: 0 }));
    return a;
  };
  const json = (status: number, v: unknown, retryAfter: string | null = null): HubAnswer => ({ status, body: JSON.stringify(v), retryAfter });
  const err = (status: number, error: string, extra: Record<string, unknown> = {}, retryAfter: string | null = null) =>
    json(status, { code: CODES[status], error, ref: "abc123", ...extra }, retryAfter);
  const itemsOf = (a: Account, keys: Iterable<string>) => [...keys].map((key) => ({ key, rev: a.docs.get(key)!.rev, value: a.docs.get(key)!.value }));

  function handle(method: string, path: string, auth: string | null, body: string | null): HubAnswer {
    const parsed = body ? JSON.parse(body) : undefined;
    log.push({ method, path, auth, body: parsed, at: Date.now() });
    if (down) throw new Error("unreachable");
    const i = forced.findIndex((f) => f.method === method);
    if (i >= 0) return forced.splice(i, 1)[0].answer;
    const t = tokens.get((auth ?? "").replace(/^Bearer /, ""));
    if (!t) return err(401, "Sign in to the hub again.", { reason: "token_revoked" });
    if (t.expired) return err(401, "Sign in to the hub again.", { reason: "token_expired" });
    if (!t.scopes.includes("sync:rw")) return err(403, "This sign-in does not include sync:rw. Ask your hub admin.");
    const a = account(t.user);
    const [route, query] = path.split("?");
    if (route === "/app/v1/sync/state" && method === "GET") return json(200, { rev: a.rev, epoch: a.epoch });
    if (route !== "/app/v1/sync") return err(404, "No such route on the hub.");
    if (method === "GET") {
      const since = Number(new URLSearchParams(query ?? "").get("since") ?? 0);
      const all = [...a.docs].filter(([, d]) => d.rev > since).sort((x, y) => x[1].rev - y[1].rev);
      const page = all.slice(0, pageSize);
      const more = all.length > page.length;
      return json(200, { rev: more ? page[page.length - 1][1].rev : a.rev, epoch: a.epoch, items: page.map(([key, d]) => ({ key, rev: d.rev, value: d.value })), more });
    }
    if (method === "DELETE") {
      a.epoch++;
      a.docs.clear();
      return json(200, { rev: a.rev, epoch: a.epoch });
    }
    if (method !== "POST") return err(405 as never, "This method is not allowed here.");
    const { since, epoch, changes } = parsed as { since?: number; epoch?: number; changes: { key: string; value: string | null }[] };
    if (changes.length > 200) return err(413, "A write carries at most 200 keys; send the rest in another write.");
    if (changes.some((c) => c.value !== null && new TextEncoder().encode(c.value).length > 2_000_000)) return err(413, "One value may hold at most 2,000,000 bytes.");
    if (epoch != null && epoch !== a.epoch) return err(409, "This account's synced copy was deleted.", { epoch: a.epoch });
    if (since != null) {
      const newer = changes.map((c) => c.key).filter((k) => (a.docs.get(k)?.rev ?? 0) > since);
      if (newer.length) return err(409, "Another device changed these settings. Reading them again.", { behind: true, rev: a.rev, items: itemsOf(a, newer) });
    }
    if (a.writes >= (opts.quotaWrites ?? Infinity)) return err(429, "This account wrote its daily number of synced changes.", {}, "3600");
    const bytes = [...a.docs.values(), ...changes].reduce((n, d) => n + (d.value?.length ?? 0), 0);
    if (bytes > (opts.quotaBytes ?? Infinity)) return err(413, "This account's synced copy is full. Remove saved items to sync more.");
    const caughtUp = since != null && since === a.rev;
    for (const c of changes) a.docs.set(c.key, { rev: ++a.rev, value: c.value });
    a.writes += changes.length;
    return json(200, { rev: a.rev, epoch: a.epoch, caught_up: caughtUp });
  }

  return {
    handle,
    log,
    forced,
    accounts,
    account,
    /** Issues `token` for `user` with `scopes`. */
    issue(token: string, user: string, scopes = ["rest:read", "sync:rw"]) {
      tokens.set(token, { user, scopes });
    },
    expire(token: string) {
      tokens.get(token)!.expired = true;
    },
    revoke(token: string) {
      tokens.delete(token);
    },
    setDown(v: boolean) {
      down = v;
    },
    /** Another computer writes `key` on the account of `user`. */
    write(user: string, key: string, value: string | null) {
      const a = account(user);
      a.docs.set(key, { rev: ++a.rev, value });
    },
    value(user: string, key: string): string | null | undefined {
      return account(user).docs.get(key)?.value;
    },
    writes: () => log.filter((r) => r.method === "POST"),
    /** The next `method` request is answered `status` with `body` (and `Retry-After`). */
    force(method: string, status: number, error: string, extra: Record<string, unknown> = {}, retryAfter: string | null = null) {
      forced.push({ method, answer: err(status, error, extra, retryAfter) });
    },
  };
}
export type FakeHub = ReturnType<typeof fakeHub>;
