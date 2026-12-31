"use client";

import { useEffect, useRef, useSyncExternalStore, type ReactNode } from "react";
import { useBackgroundPreferences } from "./preferences";
import { backgroundControls } from "@link-flowers/shared";
import { useDarkAppearance } from "./color-scheme";

function watchReducedMotion(changed: () => void) {
  const query = matchMedia("(prefers-reduced-motion: reduce)");
  query.addEventListener("change", changed);
  return () => query.removeEventListener("change", changed);
}
const reducedMotion = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
function Icon({ children, className }: { children: ReactNode; className?: string }) {
  return <svg className={className} aria-hidden="true" viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">{children}</svg>;
}
function Selected({ on }: { on: boolean }) {
  return on ? <Icon className="flower-selected"><path d="m5 12 4 4L19 6" /></Icon> : null;
}
function Unavailable({ reason }: { reason?: string }) {
  return reason ? <Icon className="flower-selected"><circle cx="12" cy="12" r="8" /><path d="m6.5 6.5 11 11" /></Icon> : null;
}

/** One header button opens the background's appearance and motion controls. */
export function BackgroundControls() {
  const { settings, update, setPaused } = useBackgroundPreferences();
  const reduced = useSyncExternalStore(watchReducedMotion, reducedMotion, () => false);
  const menu = useRef<HTMLDetailsElement>(null);
  const dark = useDarkAppearance(settings.colorScheme);
  const available = backgroundControls(settings, dark && !!settings.observer, reduced);
  const gradient = available.gradient;
  const motionReason = reduced ? "Motion Is Paused by Your Device Settings" : !available.motion ? "Gradient Has No Motion" : undefined;
  const panReason = !available.pan ? "No Artwork to Pan" : undefined;
  const cloudReason = !available.clouds ? "Turn Off Gradient Only to Show Clouds" : undefined;
  useEffect(() => {
    const outside = (event: PointerEvent) => {
      if (menu.current && event.target instanceof Node && !menu.current.contains(event.target)) menu.current.open = false;
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape" && menu.current?.open) {
        event.preventDefault();
        menu.current.open = false;
        menu.current.querySelector("summary")?.focus();
      }
    };
    document.addEventListener("pointerdown", outside);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("keydown", escape);
    };
  }, []);
  return <div className="flower-toolbar">
    <details className="flower-menu" ref={menu}>
      <summary className="flower-control" aria-label="Appearance" title="Appearance"><Icon><path d="M4 7h16M4 17h16" /><circle cx="9" cy="7" r="3" fill="var(--flower-button)" /><circle cx="15" cy="17" r="3" fill="var(--flower-button)" /></Icon></summary>
      <div className="flower-menu-panel" role="group" aria-label="Appearance">
        <h2 className="flower-menu-title">Appearance</h2>
        <div className="flower-theme" role="group" aria-label="Color Scheme">
          <div>{(["light", "dark", "system"] as const).map(scheme => <button key={scheme} type="button" className="flower-control" aria-label={scheme === "light" ? "Light Mode" : scheme === "dark" ? "Dark Mode" : "System Theme"} aria-pressed={settings.colorScheme === scheme} onClick={() => update({ colorScheme: scheme })}>{scheme === "light" ? "Light" : scheme === "dark" ? "Dark" : "System"}</button>)}</div>
        </div>
        <button type="button" className="flower-control flower-motion" disabled={!available.motion} title={motionReason} aria-description={motionReason} onClick={() => setPaused(!settings.paused)} aria-label={settings.paused ? "Play Background Motion" : "Pause Background Motion"}>
          <Icon>{settings.paused ? <path d="m8 5 11 7-11 7z" /> : <path d="M8 5v14M16 5v14" />}</Icon>
          <span>{settings.paused ? "Play Motion" : "Pause Motion"}</span>
          <Unavailable reason={motionReason} />
        </button>
        <button type="button" className="flower-control" aria-label="Pause Below Top" aria-pressed={settings.pauseBelowTop} onClick={() => update({ pauseBelowTop: !settings.pauseBelowTop })}><Icon><path d="M8 5v8M16 5v8M5 18h14M12 15v6" /></Icon><span>Pause Below Top</span><Selected on={settings.pauseBelowTop} /></button>
        <button type="button" className="flower-control" disabled={!available.pan} title={panReason} aria-description={panReason} aria-label={settings.panUp === 0 ? "Pan Up" : "Pan Down"} onClick={() => update({ panUp: settings.panUp === 0 ? 100 : 0 })}><Icon><path d={settings.panUp === 0 ? "m6 15 6-6 6 6" : "m6 9 6 6 6-6"} /></Icon><span>{settings.panUp === 0 ? "Pan Up" : "Pan Down"}</span><Unavailable reason={panReason} /></button>
        <button type="button" className="flower-control" disabled={!available.clouds} title={cloudReason} aria-description={cloudReason} aria-label="Clouds" aria-pressed={settings.showClouds} onClick={() => update({ showClouds: !settings.showClouds })}><Icon><path d="M6 18a4 4 0 1 1 .6-8A6 6 0 0 1 18 9a4.5 4.5 0 0 1 0 9Z" /></Icon><span>Clouds</span><Selected on={settings.showClouds} /><Unavailable reason={cloudReason} /></button>
        <button type="button" className="flower-control" aria-label="Gradient Only" aria-pressed={gradient} onClick={() => update({ showFlowers: gradient, showClouds: gradient, showStars: gradient })}><Icon><circle cx="12" cy="12" r="8" /><path d="m6.5 17.5 11-11" /></Icon><span>Gradient Only</span><Selected on={gradient} /></button>
        <button type="button" className="flower-control" aria-label="Hide Interface" aria-pressed={settings.interfaceHidden} onClick={() => { if (menu.current) menu.current.open = false; update({ interfaceHidden: !settings.interfaceHidden }); }}><Icon><path d="M3 3l18 18M10.6 5.1 12 5c6.5 0 10 7 10 7a18 18 0 0 1-3 3.7M6.2 6.2A19 19 0 0 0 2 12s3.5 7 10 7a12 12 0 0 0 5.8-1.5" /><path d="M9.9 9.9a3 3 0 0 0 4.2 4.2" /></Icon><span>Hide Interface</span><Selected on={settings.interfaceHidden} /></button>
      </div>
    </details>
  </div>;
}
