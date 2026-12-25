/*
 * The Blbr screen is open (specs/blbr.md): the screener panel shows it in this window. Its records panel and the
 * charts' BL/BR marks show while it is.
 */
import { screenerPanel, screenerStore } from "../../data/screener-store";

export const blbrShown = (): boolean => screenerPanel.open() && screenerPanel.placement() !== "window" && screenerStore.blbr();
