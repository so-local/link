import type { CSSProperties } from "react";

/** Keep SVG layers mounted so toggles fade without rebuilding their geometry. */
export function layerStyle(visible: boolean): CSSProperties {
  return {
    opacity: visible ? 1 : 0,
    visibility: visible ? "visible" : "hidden",
    transition: `opacity var(--flowers-fade-time) ease, visibility 0s linear ${visible ? "0ms" : "var(--flowers-fade-time)"}`,
  };
}
