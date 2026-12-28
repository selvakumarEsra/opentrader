/*
 * The browser version's symbol search asks its server (specs/web-build.md REQ-WEBB-021): the web build has no Tauri
 * internals, and before this its dialog searched the static catalogue only, so no Indian listing was ever listed.
 */
import { describe, expect, it, vi } from "vitest";

vi.mock("../../../../bindings", () => ({ commands: {}, events: {} }));

describe("REQ-WEBB-021 the symbol search's backend", () => {
  it("asks the server in the browser version, the app in the desktop app, nothing elsewhere", async () => {
    const { backendSearch } = await import("../search-model");
    expect(backendSearch(false, "web")).toBe(true);
    expect(backendSearch(true, "development")).toBe(true);
    expect(backendSearch(false, "development")).toBe(false);
  });
});
