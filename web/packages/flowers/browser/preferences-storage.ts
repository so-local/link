import { backgroundConstants, backgroundDefaults, skyConstants, type BackgroundSettings, type ObserverLocation } from "@link-flowers/shared";
import { motionConstants } from "@link-flowers/shared/settings";

export interface BackgroundPreferences extends BackgroundSettings { paused: boolean; pauseBelowTop: boolean; interfaceHidden: boolean; observer?: ObserverLocation & { source: "ip" } }
export const preferenceDefaults: BackgroundPreferences = { ...backgroundDefaults, paused: false, pauseBelowTop: true, interfaceHidden: false };
export const preferenceStorage = {
  key: "local.link.background.v1", defaults: preferenceDefaults,
  panMin: backgroundConstants.panMin, panMax: backgroundConstants.panMax,
  latitudeMax: skyConstants.latitudeMax, longitudeMax: skyConstants.longitudeMax,
  themeColor: { id: "local-link-theme-color", light: motionConstants.skyTop, dark: backgroundConstants.night.skyTop },
};

/** This closure-free boundary is also embedded in the native head script. */
export function parsePreferences(raw: string | null, storage: typeof preferenceStorage): BackgroundPreferences {
  let value: unknown;
  try { value = JSON.parse(raw ?? "null"); }
  catch { console.warn("Saved appearance could not be parsed"); return storage.defaults; }
  if (!value || typeof value !== "object" || Array.isArray(value)) return storage.defaults;
  const item = value as Record<string, unknown>;
  const colorScheme = item.colorScheme, panUp = item.panUp;
  if (colorScheme !== "light" && colorScheme !== "dark" && colorScheme !== "system") return storage.defaults;
  if (typeof panUp !== "number" || !Number.isFinite(panUp) || panUp < storage.panMin || panUp > storage.panMax) return storage.defaults;
  for (const key of ["showClouds", "showFlowers", "showStars", "paused"]) if (typeof item[key] !== "boolean") return storage.defaults;
  if (item.pauseBelowTop !== undefined && typeof item.pauseBelowTop !== "boolean") return storage.defaults;
  let observer: BackgroundPreferences["observer"];
  if (item.observer !== undefined) {
    if (!item.observer || typeof item.observer !== "object" || Array.isArray(item.observer)) return storage.defaults;
    const at = item.observer as Record<string, unknown>;
    if (at.source === "ip") {
      if (typeof at.latitude !== "number" || typeof at.longitude !== "number" || !Number.isFinite(at.latitude) || !Number.isFinite(at.longitude) || Math.abs(at.latitude) > storage.latitudeMax || Math.abs(at.longitude) > storage.longitudeMax) return storage.defaults;
      observer = { latitude: at.latitude, longitude: at.longitude, source: "ip" };
    }
  }
  return { colorScheme, panUp, showClouds: item.showClouds as boolean, showFlowers: item.showFlowers as boolean,
    showStars: item.showStars as boolean, paused: item.paused as boolean, pauseBelowTop: typeof item.pauseBelowTop === "boolean" ? item.pauseBelowTop : storage.defaults.pauseBelowTop, interfaceHidden: item.interfaceHidden === true, observer };
}

/** A native head node has one owner across React hydration and navigation. */
export function applyThemeColor(theme: "light" | "dark", colors: typeof preferenceStorage.themeColor) {
  let meta = document.getElementById(colors.id) as HTMLMetaElement | null;
  if (!meta) {
    meta = document.createElement("meta");
    meta.id = colors.id;
    meta.name = "theme-color";
    document.head.appendChild(meta);
  }
  meta.content = colors[theme];
}

function prepareAppearance(parse: typeof parsePreferences, storage: typeof preferenceStorage, color: typeof applyThemeColor) {
  let settings = storage.defaults;
  try { settings = parse(localStorage.getItem(storage.key), storage); }
  catch { console.warn("Saved appearance storage is unavailable"); }
  const root = document.documentElement;
  root.dataset.backgroundColorScheme = settings.colorScheme;
  const theme = settings.colorScheme === "system" ? (matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light") : settings.colorScheme;
  root.dataset.theme = theme;
  color(theme, storage.themeColor);
  root.dataset.backgroundPaused = String(settings.paused);
  root.dataset.backgroundInterfaceHidden = String(settings.interfaceHidden);
}

export const appearanceScript = `(${prepareAppearance.toString()})(${parsePreferences.toString()},${JSON.stringify(preferenceStorage).replace(/</g, "\\u003c")},${applyThemeColor.toString()});`;
