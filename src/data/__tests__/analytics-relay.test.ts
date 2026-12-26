import { afterEach, describe, expect, it, vi } from "vitest";

// REQ-UPS-015: the desktop's usage events never go to upstream's web version; only to the fork's own relay
// (VITE_ANALYTICS_URL), and nowhere without one.
vi.mock("../../bindings", () => ({ commands: {} }));

afterEach(() => {
  vi.unstubAllEnvs();
  vi.resetModules();
});

describe("the usage events' relay on the desktop", () => {
  it("is none without VITE_ANALYTICS_URL: statistics are unavailable even with a project key", async () => {
    vi.stubEnv("VITE_POSTHOG_KEY", "key");
    vi.stubEnv("VITE_ANALYTICS_URL", undefined);
    const a = await import("../analytics");
    expect(a.ANALYTICS_HOST).toBe("");
    expect(a.analyticsAvailable()).toBe(false);
  });

  it("is the fork's relay when the build names one", async () => {
    vi.stubEnv("VITE_ANALYTICS_URL", "https://relay.example/ingest/");
    const a = await import("../analytics");
    expect(a.ANALYTICS_HOST).toBe("https://relay.example/ingest");
    expect(a.ANALYTICS_HOST).not.toMatch(/opentrader\.markets/);
  });
});
