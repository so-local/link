import { backgroundConstants } from "@link-flowers/shared";
import { motionConstants } from "@link-flowers/shared/settings";

export function ControlStyle() {
  return <style>{`
    :root { --flower-panel: #ffffffe6; --flower-ink: #18181b; --flower-button: #ffffffcc; --flower-selected: #ffffff; --flower-outline: #18181b18; --flower-sky-top: ${motionConstants.skyTop}; --flower-sky-bottom: ${motionConstants.skyBottom}; background-color: var(--flower-sky-top); }
    :root[data-theme="dark"] { --flower-panel: #0a0a0a; --flower-ink: #ffffff; --flower-button: #242424; --flower-selected: #303030; --flower-outline: #ffffff30; --flower-sky-top: ${backgroundConstants.night.skyTop}; --flower-sky-bottom: ${backgroundConstants.night.skyBottom}; color-scheme: dark; }
    .flower-backdrop { position: fixed; inset: 0; z-index: -10; pointer-events: none; background: linear-gradient(var(--flower-sky-top), var(--flower-sky-bottom)); }
    body:has(.flower-backdrop) { background-color: transparent; }
    .flower-toolbar { display: flex; align-items: center; justify-content: center; flex-wrap: wrap; gap: 6px; color: var(--flower-ink); font: 16px/1.5 var(--font-geist-sans, system-ui), sans-serif; }
    .flower-control { display: inline-flex; align-items: center; justify-content: center; flex: none; width: 44px; height: 44px; padding: 10px; border: 1px solid var(--flower-outline); border-radius: 999px; background: var(--flower-button); color: inherit; box-shadow: 0 4px 6px #00000015, 0 2px 4px #00000010; backdrop-filter: blur(12px); font: inherit; cursor: pointer; }
    .flower-control[aria-pressed="true"] { background: var(--flower-selected); box-shadow: inset 0 0 0 1px currentColor, 0 4px 6px #00000015; }
    .flower-control:disabled { box-shadow: none; cursor: default; }
    .flower-control:focus-visible { outline: 2px solid currentColor; outline-offset: 3px; }
    .flower-menu { position: relative; }
    .flower-menu > summary { list-style: none; }
    .flower-menu > summary::-webkit-details-marker { display: none; }
    .flower-menu-panel { position: absolute; z-index: 40; top: calc(100% + 8px); right: 0; display: flex; flex-direction: column; gap: 6px; width: min(300px, calc(100vw - 32px)); max-height: calc(100dvh - 92px); overflow-y: auto; padding: 12px; border: 1px solid var(--flower-outline); border-radius: 20px; background: var(--flower-panel); box-shadow: 0 12px 32px #00000025; backdrop-filter: blur(20px); }
    .flower-menu:not([open]) .flower-menu-panel { display: none; }
    .flower-menu-panel .flower-control { justify-content: flex-start; gap: 12px; width: 100%; height: auto; min-height: 44px; padding: 10px 14px; text-align: left; }
    .flower-control svg { flex: none; }
    .flower-selected { margin-left: auto; }
    .flower-menu-title { margin: 0 0 6px; padding: 4px 12px; font-size: 24px; font-weight: 600; line-height: 1.25; letter-spacing: -.025em; }
    .flower-theme { margin: 0 0 6px; padding: 0; border: 0; min-width: 0; }
    .flower-theme > div { display: flex; gap: 6px; }
    .flower-theme .flower-control { flex: 1; justify-content: center; width: 0; padding-inline: 8px; }
    :root { --flower-interface-fade: ${backgroundConstants.fadeTime}ms; }
    :root[data-background-paused="true"] { --flower-interface-fade: 0ms; }
    :root[data-background-interface-hidden="true"] { overflow: hidden; }
    .flower-interface { display: contents; }
    .flower-interface > * { transition: opacity var(--flower-interface-fade) ease, visibility 0s; }
    :root[data-background-interface-hidden="true"] .flower-interface > * { opacity: 0; visibility: hidden; transition: opacity var(--flower-interface-fade) ease, visibility 0s var(--flower-interface-fade); }
    @media (prefers-reduced-motion: reduce) { :root { --flower-interface-fade: 0ms; } }
  `}</style>;
}
