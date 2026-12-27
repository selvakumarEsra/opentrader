import { describe, expect, it, vi } from "vitest";

vi.mock("../../bindings", () => ({ commands: {} }));
vi.mock("../../data/hub/session", () => ({}));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: async () => undefined }));

const { hubPricesTicker, statedPriceError, MAX_STATED_PRICE } = await import("../idea-price");
const { pictureError, pictureUpload, MAX_PICTURE_BYTES } = await import("../../data/community/chart-share");

// specs/hub-community.md REQ-COMC-020.A1, A2
describe("who prices a new idea", () => {
  it("the hub prices Indian listings; any other states its price", () => {
    for (const t of ["NSE:ABB", "t:NSE:ADANIPORTS", "bse:500002", "MCX:GOLD"]) expect(hubPricesTicker(t), t).toBe(true);
    for (const t of ["NASDAQ:AAPL", "t:NYSE:IBM", "LSE:VOD", "AAPL"]) expect(hubPricesTicker(t), t).toBe(false);
  });

  it("a stated price is above 0 and at most 10,000,000, as the hub takes it", () => {
    expect(statedPriceError(198.5)).toBeNull();
    expect(statedPriceError(MAX_STATED_PRICE)).toBeNull();
    for (const v of [0, -1, MAX_STATED_PRICE + 0.01, NaN, Infinity, null, undefined]) expect(statedPriceError(v), String(v)).toMatch(/above 0 and at most 10,000,000/);
  });
});

// specs/hub-community.md REQ-COMC-021.A2
describe("pictures the hub would refuse", () => {
  it("only WebP, PNG or JPEG of at most 1.5 MB", () => {
    expect(pictureError("image/webp", MAX_PICTURE_BYTES)).toBeNull();
    expect(pictureError("image/png", 10)).toBeNull();
    expect(pictureError("image/jpeg", 10)).toBeNull();
    expect(pictureError("image/gif", 10)).toBe("The picture is not valid: send a WebP, PNG or JPEG.");
    expect(pictureError("image/png", MAX_PICTURE_BYTES + 1)).toBe("The picture is too large: 1.5 MB at most.");
  });

  it("an upload over the limit is refused before it is sent", async () => {
    await expect(pictureUpload(new Blob([new Uint8Array(MAX_PICTURE_BYTES + 1)], { type: "image/webp" }))).rejects.toThrow("1.5 MB at most");
    expect(await pictureUpload(new Blob([new Uint8Array([1, 2, 3])], { type: "image/png" }))).toEqual({ image: "AQID", imageType: "image/png" });
  });
});

// specs/hub-community.md REQ-COMC-020.A2
describe("showing what the hub sends", () => {
  it("an idea the author priced is client-priced; the hub's and an older hub's are not", async () => {
    const { clientPriced } = await import("../idea-price");
    expect(clientPriced({ price_source: "client" })).toBe(true);
    expect(clientPriced({ price_source: "hub" })).toBe(false);
    expect(clientPriced({})).toBe(false);
  });

});
