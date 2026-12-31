"use client";

import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { backgroundConstants, validateObserver, type ObserverLocation } from "@link-flowers/shared";
import { FlowerScene } from "./scene";
import { ControlStyle } from "./control-style";
import { applyThemeColor, parsePreferences, preferenceDefaults as defaults, preferenceStorage, type BackgroundPreferences } from "./preferences-storage";

export type { BackgroundPreferences } from "./preferences-storage";
const storageKey = preferenceStorage.key;
type Context = {
  settings: BackgroundPreferences;
  update: (change: Partial<BackgroundPreferences>) => void;
  reset: () => void;
  setPaused: (paused: boolean) => void;
  hydrated: boolean;
};
const BackgroundContext = createContext<Context | null>(null);

function readSettings(): BackgroundPreferences {
  try {
    return parsePreferences(localStorage.getItem(storageKey), preferenceStorage);
  } catch { console.warn("Saved appearance storage is unavailable"); return defaults; }
}

export function BackgroundProvider({ children, locate }: { children: ReactNode; locate?: () => Promise<ObserverLocation | undefined> }) {
  const [settings, setSettings] = useState<BackgroundPreferences>(defaults);
  const [hydrated, setHydrated] = useState(false);
  const appearanceChange = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const wasInterfaceHidden = useRef(false);
  const locationRequest = useRef<{ locate: typeof locate; request: Promise<ObserverLocation | undefined> } | undefined>(undefined);
  useEffect(() => () => { clearTimeout(appearanceChange.current); delete document.documentElement.dataset.appearanceChanging; }, []);
  useLayoutEffect(() => { setSettings(readSettings()); setHydrated(true); }, []);
  useEffect(() => {
    if (hydrated) try { localStorage.setItem(storageKey, JSON.stringify(settings)); } catch { /* Settings still work when storage is unavailable. */ }
  }, [settings, hydrated]);
  useEffect(() => {
    if (!hydrated || settings.observer || !locate) return;
    let active = true;
    const previous = locationRequest.current;
    const request = previous && previous.locate === locate ? previous.request : Promise.resolve().then(locate)
      .then(observer => observer ? validateObserver(observer) : undefined)
      .catch(error => { console.warn("Automatic star location lookup failed", error); return undefined; });
    locationRequest.current = { locate, request };
    request.then(observer => {
      if (!active || !observer) return;
      const position = { ...observer, source: "ip" as const };
      setSettings(old => old.observer ? old : { ...old, observer: position });
    });
    return () => { active = false; };
  }, [hydrated, settings.observer, locate]);
  useLayoutEffect(() => {
    const query = matchMedia("(prefers-color-scheme: dark)");
    const apply = () => {
      const root = document.documentElement;
      const theme = settings.colorScheme === "system" ? (query.matches ? "dark" : "light") : settings.colorScheme;
      if (root.dataset.theme !== theme) {
        clearTimeout(appearanceChange.current);
        root.dataset.appearanceChanging = "true";
        appearanceChange.current = setTimeout(() => { delete root.dataset.appearanceChanging; }, backgroundConstants.fadeTime + 50);
      }
      root.dataset.backgroundColorScheme = settings.colorScheme;
      root.dataset.theme = theme;
      applyThemeColor(theme, preferenceStorage.themeColor);
    };
    const changed = () => { if (settings.colorScheme === "system") apply(); };
    apply();
    query.addEventListener("change", changed);
    return () => query.removeEventListener("change", changed);
  }, [settings.colorScheme]);
  useLayoutEffect(() => { document.documentElement.dataset.backgroundPaused = String(settings.paused); }, [settings.paused]);
  useLayoutEffect(() => {
    document.documentElement.dataset.backgroundInterfaceHidden = String(settings.interfaceHidden);
    if (settings.interfaceHidden || wasInterfaceHidden.current) document.querySelector<HTMLElement>(".flower-menu > summary")?.focus();
    wasInterfaceHidden.current = settings.interfaceHidden;
    return () => { delete document.documentElement.dataset.backgroundInterfaceHidden; };
  }, [settings.interfaceHidden]);
  useEffect(() => {
    const changed = (event: StorageEvent) => { if (event.key === storageKey) setSettings(readSettings()); };
    window.addEventListener("storage", changed);
    return () => window.removeEventListener("storage", changed);
  }, []);
  const update = useCallback((change: Partial<BackgroundPreferences>) => {
    setSettings(old => ({ ...old, ...change }));
  }, []);
  useEffect(() => {
    if (!settings.interfaceHidden) return;
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.defaultPrevented) { event.preventDefault(); update({ interfaceHidden: false }); }
    };
    window.addEventListener("keydown", escape);
    return () => window.removeEventListener("keydown", escape);
  }, [settings.interfaceHidden, update]);
  const reset = useCallback(() => { setSettings({ ...defaults }); }, []);
  const setPaused = useCallback((paused: boolean) => { setSettings(old => ({ ...old, paused })); }, []);
  return <BackgroundContext.Provider value={{ settings, update, reset, setPaused, hydrated }}><ControlStyle />{children}</BackgroundContext.Provider>;
}

export function useBackgroundPreferences() {
  const context = useContext(BackgroundContext);
  if (!context) throw new Error("Background controls require BackgroundProvider");
  return context;
}

export function ManagedFlowerBackground() {
  const { settings, hydrated } = useBackgroundPreferences();
  return <><div className="flower-backdrop" aria-hidden="true" />{hydrated && <FlowerScene {...settings} fixed />}</>;
}

/** Keep page content and navigation mounted while hiding their controls. */
export function BackgroundInterface({ children }: { children: ReactNode }) {
  const { settings: { interfaceHidden } } = useBackgroundPreferences();
  return <div className="flower-interface" data-hidden={interfaceHidden} aria-hidden={interfaceHidden || undefined} inert={interfaceHidden}>{children}</div>;
}
