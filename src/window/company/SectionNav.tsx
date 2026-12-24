/*
 * The Company page's section nav (specs/fundamentals-view.md REQ-FUND-003): one tab per section, each scrolling to
 * its section; the section in view is the current tab (bold, #7aa7ff underline, aria-current).
 *
 * The section in view is the last one, in page order, whose top has reached the middle of the page's scroll area
 * (measured on every scroll, so a tall section above one that has taken the screen does not stay current).
 */
import { createSignal, For, onCleanup, onMount } from "solid-js";
import "./company-page.css";

const SECTION_TABS = [
  { id: "summary", label: "Summary" },
  { id: "chart", label: "Chart" },
  { id: "quarters", label: "Quarters" },
  { id: "pl", label: "Profit & Loss" },
  { id: "bs", label: "Balance Sheet" },
  { id: "cf", label: "Cash Flow" },
  { id: "ratios", label: "Ratios" },
] as const;

type SectionId = (typeof SECTION_TABS)[number]["id"];

export function SectionNav() {
  const [current, setCurrent] = createSignal<SectionId>("summary");
  let nav!: HTMLElement;

  const sections = (): { id: SectionId; el: HTMLElement }[] => {
    const page = nav.parentElement;
    if (!page) return [];
    return SECTION_TABS.flatMap((t) => {
      const el = page.querySelector<HTMLElement>(`#${t.id}`);
      return el ? [{ id: t.id, el }] : [];
    });
  };

  onMount(() => {
    const scroller = nav.closest<HTMLElement>(".company-page");
    if (!scroller) return;
    // Seven rectangles a scroll: measured at once, no throttling needed.
    const onScroll = () => {
      const middle = scroller.getBoundingClientRect().top + scroller.clientHeight / 2;
      const passed = sections().filter((s) => s.el.getBoundingClientRect().top <= middle);
      const last = passed[passed.length - 1];
      if (last) setCurrent(last.id);
    };
    scroller.addEventListener("scroll", onScroll, { passive: true });
    onCleanup(() => scroller.removeEventListener("scroll", onScroll));
  });

  const go = (event: MouseEvent, id: SectionId) => {
    event.preventDefault();
    const target = sections().find((s) => s.id === id);
    if (!target) return;
    setCurrent(id);
    target.el.scrollIntoView?.({ behavior: "smooth", block: "start" });
  };

  return (
    <nav ref={nav} class="company-nav" aria-label="Sections">
      <For each={SECTION_TABS}>
        {(t) => (
          <a
            href={`#${t.id}`}
            class="company-nav-tab"
            classList={{ "company-nav-tab-active": current() === t.id }}
            aria-current={current() === t.id ? "true" : undefined}
            onClick={(e) => go(e, t.id)}
          >
            {t.label}
          </a>
        )}
      </For>
    </nav>
  );
}
