// specs/upstream-sync.md REQ-UPS-017.A3: a script with `confirm=true` inputs asks for them when added to a chart.
import { describe, expect, it } from "vitest";
import type { IndicatorRegistryEntry } from "lightweight-charts-indicators";
import { closeConfirmDialog, confirmDialog, confirmStudyInputs } from "../confirm-inputs";
import { cancelPointRequest, pointRequest, setPickable } from "../point-request";

const entry = (inputConfig: unknown[]) => ({ name: "My script", shortName: "MS", inputConfig }) as unknown as IndicatorRegistryEntry;
const settle = async () => {
  for (let i = 0; i < 5; i++) await Promise.resolve();
};

describe("REQ-UPS-017.A3 confirm inputs when a script is added", () => {
  it("a script without confirm inputs is added with its values, nothing asked", async () => {
    const got = await confirmStudyInputs({ tabId: "a", paneIndex: 0 }, entry([{ id: "len", type: "int", defval: 14 }]), { len: 14 });
    expect(got).toEqual({ len: 14 });
    expect(confirmDialog()).toBeNull();
  });

  it("other confirm inputs are asked in the Confirm Inputs dialog; Apply gives its values, cancel adds nothing", async () => {
    const e = entry([
      { id: "len", type: "int", defval: 14, confirm: true },
      { id: "src", type: "source", defval: "close" },
      { id: "secret", type: "int", defval: 1, confirm: true, hidden: true },
    ]);
    const run = confirmStudyInputs({ tabId: "b", paneIndex: 0 }, e, { len: 14, src: "close" });
    const req = confirmDialog()!;
    expect(req.title).toBe("Confirm Inputs");
    expect(req.inputConfig.map((c) => c.id)).toEqual(["len"]);
    closeConfirmDialog(req, { ...req.inputs, len: 21 });
    expect(await run).toEqual({ len: 21, src: "close" });
    expect(confirmDialog()).toBeNull();

    const cancelled = confirmStudyInputs({ tabId: "b", paneIndex: 0 }, e, { len: 14 });
    closeConfirmDialog(confirmDialog()!, null);
    expect(await cancelled).toBeNull();
  });

  it("confirm time and price inputs are clicked on a chart that takes points, then the dialog asks the rest", async () => {
    const target = { tabId: "c", paneIndex: 0 };
    setPickable(target, true);
    const e = entry([
      { id: "t", type: "time", defval: 0, confirm: true, inline: "A" },
      { id: "p", type: "price", defval: 0, confirm: true, inline: "A" },
      { id: "len", type: "int", defval: 5, confirm: true },
    ]);
    const run = confirmStudyInputs(target, e, {});
    await settle();
    expect(pointRequest()?.kind).toBe("all");
    pointRequest()!.resolve({ time: 1_700_000_000, price: 101.5 });
    await settle();
    const req = confirmDialog()!;
    expect(req.inputs).toMatchObject({ t: 1_700_000_000_000, p: 101.5 });
    closeConfirmDialog(req, req.inputs);
    expect(await run).toMatchObject({ t: 1_700_000_000_000, p: 101.5 });

    // Escape on the chart adds nothing.
    const cancelled = confirmStudyInputs(target, e, {});
    await settle();
    cancelPointRequest();
    expect(await cancelled).toBeNull();
    setPickable(target, false);
  });
});
