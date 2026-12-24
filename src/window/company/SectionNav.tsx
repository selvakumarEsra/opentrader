/*
 * The Company page's section nav (specs/fundamentals-view.md REQ-FUND-003): one tab per section, each scrolling to
 * its section; the section in view is the current tab (bold, #7aa7ff underline, aria-current).
 *
 * The section in view is the first one, in page order, crossing the top half of the page's scroll area, as an
 * IntersectionObserver reports it; where there is none, a scroll listener measures the sections instead.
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
    const found = sections();
    if (typeof IntersectionObserver === "function") {
      const inView = new Set<Element>();
      const observer = new IntersectionObserver(
        (entries) => {
          for (const e of entries) {
            if (e.isIntersecting) inView.add(e.target);
            else inView.delete(e.target);
          }
          const first = found.find((s) => inView.has(s.el));
          if (first) setCurrent(first.id);
        },
        { root: scroller, rootMargin: "0px 0px -50% 0px" },
      );
      for (const s of found) observer.observe(s.el);
      onCleanup(() => observer.disconnect());
    } else if (scroller) {
      const onScroll = () => {
        const top = scroller.getBoundingClientRect().top + scroller.clientHeight / 2;
        const passed = found.filter((s) => s.el.getBoundingClientRect().top <= top);
        const last = passed[passed.length - 1];
        if (last) setCurrent(last.id);
      };
      scroller.addEventListener("scroll", onScroll, { passive: true });
      onCleanup(() => scroller.removeEventListener("scroll", onScroll));
    }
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
