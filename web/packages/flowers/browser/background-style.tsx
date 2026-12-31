import { backgroundConstants } from "@link-flowers/shared";

/** Instance-scoped theme rules also work before hydration and follow OS changes. */
export function BackgroundStyle({ id }: { id: string }) {
  const night = backgroundConstants.night;
  const dark = `
    --flowers-sky-top: ${night.skyTop};
    --flowers-sky-bottom: ${night.skyBottom};
    --flowers-cloud: ${night.cloud};
    --flowers-cloud-shade: ${night.cloudShade};
    --flowers-cloud-opacity: ${night.cloudOpacity};
    --flowers-ground-top: ${night.groundTop};
    --flowers-ground-middle: ${night.groundMiddle};
    --flowers-ground-bottom: ${night.groundBottom};
    --flowers-plant-filter: ${night.plantFilter};
    --flowers-stars-opacity: 1;
  `;
  return <style>{`
    #${id} { --flowers-pan-time: ${backgroundConstants.panTime}ms; --flowers-fade-time: ${backgroundConstants.fadeTime}ms; }
    #${id} linearGradient stop { transition: stop-color var(--flowers-fade-time) ease; }
    #${id} [data-cloud-shape] path { transition: fill var(--flowers-fade-time) ease; }
    #${id}[data-color-scheme="dark"] { ${dark} }
    @media (prefers-color-scheme: dark) { #${id}[data-color-scheme="system"] { ${dark} } }
    @media (prefers-reduced-motion: reduce) { #${id} { --flowers-pan-time: 0ms; --flowers-fade-time: 0ms; } }
    #${id}[data-paused="true"] { --flowers-pan-time: 0ms; --flowers-fade-time: 0ms; }
    #${id}[data-initializing="true"] { --flowers-pan-time: 0ms; --flowers-fade-time: 0ms; }
  `}</style>;
}
