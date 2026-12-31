"use client";

import { useLayoutEffect, useSyncExternalStore, type ReactNode } from "react";
import { createPortal } from "react-dom";

/** Page-specific navigation occupies the persistent site's header. */
function watchHeader(changed: () => void) {
  const observer = new MutationObserver(changed);
  observer.observe(document.documentElement, { childList: true, subtree: true });
  return () => observer.disconnect();
}
const headerTarget = () => document.getElementById("site-navigation");
const serverTarget = () => null;
export function HeaderNavigation({ children }: { children: ReactNode }) {
  const target = useSyncExternalStore(watchHeader, headerTarget, serverTarget);
  useLayoutEffect(() => {
    if (!target) return;
    const header = target.closest("header");
    if (!header) return;
    const root = document.documentElement;
    const brand = header.querySelector<HTMLElement>(".site-brand-frame");
    let height = 0, brandHeight = 0, lastCollapse = -1, frame = 0;
    const place = () => {
      frame = 0;
      const collapse = Math.min(Math.max(scrollY, 0), brandHeight);
      if (collapse === lastCollapse) return;
      lastCollapse = collapse;
      root.style.setProperty("--site-header-height", `${height - collapse}px`);
    };
    const measure = () => {
      cancelAnimationFrame(frame);
      height = header.getBoundingClientRect().height;
      brandHeight = brand?.getBoundingClientRect().height ?? 0;
      header.style.setProperty("--site-brand-height", `${brandHeight}px`);
      lastCollapse = -1;
      place();
    };
    const scroll = () => { if (!frame) frame = requestAnimationFrame(place); };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(header);
    window.addEventListener("scroll", scroll, { passive: true });
    return () => {
      observer.disconnect();
      window.removeEventListener("scroll", scroll);
      cancelAnimationFrame(frame);
      header.style.removeProperty("--site-brand-height");
      root.style.removeProperty("--site-header-height");
    };
  }, [target]);
  return target ? createPortal(children, target) : <div data-header-navigation-fallback="">{children}</div>;
}
