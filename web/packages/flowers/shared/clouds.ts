import { motionConstants as constants } from "./settings";

export interface CloudLayout { x: number; y: number; skyY: number; scale: number; speed: number; phase: number; padding: number }
export const cloudConstants = { halfWidth: 180, top: 77, bottom: 44, widthScale: .0012, heightScale: .002, gap: .14, minimumGap: 48, wrapMargin: 16, breathX: .012, breathY: .018, breathPeriod: 24000 } as const;
const placements = [[.1, -.1, .7, .18], [.55, .16, 1, .39], [.9, .35, .8, .61], [.2, .52, .6, .82]] as const;

/** Reserve the full animated cloud outline, pointer movement, and a band of sky above the highest hill. */
export function createClouds(width: number, height: number, horizon: number, skyStrength: number): CloudLayout[] {
  const gap = Math.max(cloudConstants.minimumGap, height * cloudConstants.gap);
  const parallax = skyStrength * constants.skyVertical + constants.skyDriftY;
  const available = Math.max(0, height - 2 * parallax);
  const size = Math.min(width * cloudConstants.widthScale, height * cloudConstants.heightScale, available / ((cloudConstants.top + cloudConstants.bottom) * (1 + cloudConstants.breathY)));
  return placements.map(([x, y, speed, skyY], index) => {
    const scale = size * speed;
    const top = cloudConstants.top * scale * (1 + cloudConstants.breathY) + parallax;
    const bottom = height - cloudConstants.bottom * scale * (1 + cloudConstants.breathY) - parallax;
    return {
      x: x * width, y: Math.min(y * height, horizon - gap - parallax - cloudConstants.bottom * scale * (1 + cloudConstants.breathY)),
      skyY: Math.min(bottom, Math.max(top, skyY * height)),
      scale, speed, phase: index * 1.7,
      padding: cloudConstants.halfWidth * scale * (1 + cloudConstants.breathX) + skyStrength + cloudConstants.wrapMargin,
    };
  });
}

/** The sky composition fills the frame independently of the field's horizon. */
export function cloudPanOffset(cloud: Pick<CloudLayout, "y" | "skyY">, panUp: number): number {
  return (cloud.skyY - cloud.y) * panUp / 100;
}

/** Always drift right; wrapping occurs only after the entire cloud has left the viewport. */
export function cloudX(cloud: CloudLayout, width: number, time: number): number {
  const span = width + cloud.padding * 2;
  return ((cloud.x + time / constants.cloudPeriod * width * cloud.speed + cloud.padding) % span + span) % span - cloud.padding;
}

export function cloudPulse(time: number, phase: number): number {
  return Math.sin(time / cloudConstants.breathPeriod * Math.PI * 2 + phase);
}
