import { motionConstants, type SceneSettings } from "./settings";
import type { Plant } from "./field";

export interface BackgroundSettings {
  colorScheme: "light" | "dark" | "system";
  /** Camera tilt, from the field at 0 to clouds alone at 100. */
  panUp: number;
  showClouds: boolean;
  showFlowers: boolean;
  showStars: boolean;
}

export const backgroundDefaults: BackgroundSettings = { colorScheme: "system", panUp: 0, showClouds: true, showFlowers: true, showStars: true };
export const backgroundConstants = {
  panMin: 0, panMax: 100, panTime: 900, fadeTime: 240,
  night: {
    skyTop: "#000000", skyBottom: "#111111", cloud: "#353535", cloudShade: "#292929", cloudOpacity: 1,
    groundTop: "#324d42", groundMiddle: "#263e34", groundBottom: "#1a3028",
    plantFilter: "brightness(.55) saturate(.75)",
  },
} as const;

export function resolveBackground(options: Partial<BackgroundSettings> = {}): BackgroundSettings {
  const result = { ...backgroundDefaults, ...options };
  if (!["light", "dark", "system"].includes(result.colorScheme)) throw new RangeError("Invalid background color scheme");
  if (!Number.isFinite(result.panUp) || result.panUp < backgroundConstants.panMin || result.panUp > backgroundConstants.panMax) throw new RangeError("Invalid background pan");
  for (const key of ["showClouds", "showFlowers", "showStars"] as const) if (typeof result[key] !== "boolean") throw new RangeError(`Invalid background visibility: ${key}`);
  return result;
}

/** Describe the composition the camera can show, including optional night stars. */
export function visibleBackground(settings: BackgroundSettings, nightStarsAvailable: boolean) {
  const flowers = settings.showFlowers && settings.panUp < backgroundConstants.panMax;
  const clouds = settings.showClouds;
  const stars = settings.showStars && nightStarsAvailable;
  return { flowers, clouds, stars, gradient: !flowers && !clouds && !stars };
}

/** Controls remain available when they can change or restore visible artwork. */
export function backgroundControls(settings: BackgroundSettings, nightStarsAvailable: boolean, reducedMotion: boolean) {
  const layers = visibleBackground(settings, nightStarsAvailable);
  const gradientOnly = !settings.showFlowers && !settings.showClouds && !settings.showStars;
  return {
    gradient: layers.gradient,
    motion: !reducedMotion && !layers.gradient,
    pan: settings.showFlowers || settings.showClouds,
    clouds: !gradientOnly,
  };
}

/** Clear the tallest possible flower, including wind and pointer movement, on any viewport. */
export function fieldPanOffset(plants: Plant[], height: number, settings: SceneSettings, panUp: number): number {
  const top = Math.min(0, ...plants.map(f => f.y - f.length * f.scale - f.headSize * f.scale / 2 - settings.flowerStrength * motionConstants.verticalPush));
  return (height - top) * panUp / backgroundConstants.panMax;
}
