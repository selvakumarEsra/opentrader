/** WEBB-DOC REQ-WEBB-003 / REQ-WEBB-020.A4: a call the server answers 401 (the session ended) sends the page through
 *  the hub sign-in again, once, back to where it was. */
import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("../../data/alert-store", () => ({ alertStore: { enabledRules: () => [] } }));
vi.mock("../../data/app-events", () => ({ emitAppEvent: vi.fn() }));

afterEach(() => {
  vi.unstubAllGlobals();
  vi.resetModules();
});

describe("the web server's 401", () => {
  it("signs in again once and rejects the call", async () => {
    const assign = vi.fn();
    vi.stubGlobal("location", { pathname: "/", search: "?symbol=NSE:RELIANCE", assign, protocol: "https:", host: "app.hub.example" });
    vi.stubGlobal("fetch", vi.fn(async () => new Response(JSON.stringify("sign in to the market data hub"), { status: 401 })));
    const server = await import("../server");
    await expect(server.call("server_clock", {})).rejects.toBe("sign in to the market data hub");
    await expect(server.call("server_clock", {})).rejects.toBeTruthy();
    expect(assign).toHaveBeenCalledTimes(1);
    expect(assign).toHaveBeenCalledWith("/hub-auth/start?return=%2F%3Fsymbol%3DNSE%3ARELIANCE");
  });
});
