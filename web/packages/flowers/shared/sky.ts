import catalog from "./stars.json";

export interface ObserverLocation { latitude: number; longitude: number }
export interface CatalogStar { id: number; ra: number; dec: number; magnitude: number; pmRA: number; pmDec: number; motionEpoch: number }
export interface SkyStar { id: number; x: number; y: number; radius: number; opacity: number }
export const skyConstants = {
  radians: Math.PI / 180, day: 86400000, julianUnix: 2440587.5, j2000: 2451545,
  century: 36525, refreshTime: 30000, minimumTime: Date.UTC(1900, 0, 1), maximumTime: Date.UTC(2100, 0, 1),
  catalogMotionEpoch: 1991.25,
  latitudeMax: 90, longitudeMax: 180,
  maximumMagnitude: 4.5,
} as const;
export const starCatalog: readonly CatalogStar[] = catalog.map(([id, ra, dec, magnitude, pmRA, pmDec]) => ({ id, ra, dec, magnitude, pmRA, pmDec, motionEpoch: skyConstants.catalogMotionEpoch }));
const rad = skyConstants.radians;
const wrap = (degrees: number) => (degrees % 360 + 360) % 360;

export function validateObserver(observer: ObserverLocation): ObserverLocation {
  if (!Number.isFinite(observer.latitude) || Math.abs(observer.latitude) > skyConstants.latitudeMax || !Number.isFinite(observer.longitude) || Math.abs(observer.longitude) > skyConstants.longitudeMax) throw new RangeError("Invalid star map location");
  return observer;
}
export function validateSkyTime(time: number): number {
  if (!Number.isFinite(time) || time < skyConstants.minimumTime || time > skyConstants.maximumTime) throw new RangeError("Star map time must be between 1900 and 2100");
  return time;
}

/** Greenwich mean sidereal angle in degrees. UTC dates include the season as well as the hour. */
export function siderealTime(time: number): number {
  const days = (validateSkyTime(time) / skyConstants.day + skyConstants.julianUnix) - skyConstants.j2000;
  const t = days / skyConstants.century;
  return wrap(280.46061837 + 360.98564736629 * days + .000387933 * t * t - t * t * t / 38710000);
}

/** Advance ICRS coordinates from their proper-motion epoch, then precess the J2000 axes (IAU 1976). */
export function precess(star: Pick<CatalogStar, "ra" | "dec"> & Partial<Pick<CatalogStar, "pmRA" | "pmDec" | "motionEpoch">>, time: number): { ra: number; dec: number } {
  const t = ((validateSkyTime(time) / skyConstants.day + skyConstants.julianUnix) - skyConstants.j2000) / skyConstants.century;
  const zeta = (2306.2181 * t + .30188 * t * t + .017998 * t * t * t) / 3600 * rad;
  const z = (2306.2181 * t + 1.09468 * t * t + .018203 * t * t * t) / 3600 * rad;
  const theta = (2004.3109 * t - .42665 * t * t - .041833 * t * t * t) / 3600 * rad;
  const years = t * 100 + 2000 - (star.motionEpoch ?? 2000);
  const ra = (star.ra + (star.pmRA ?? 0) * years / (3600000 * Math.max(.000001, Math.cos(star.dec * rad)))) * rad + zeta;
  const dec = (star.dec + (star.pmDec ?? 0) * years / 3600000) * rad;
  const a = Math.cos(dec) * Math.sin(ra);
  const b = Math.cos(theta) * Math.cos(dec) * Math.cos(ra) - Math.sin(theta) * Math.sin(dec);
  const c = Math.sin(theta) * Math.cos(dec) * Math.cos(ra) + Math.cos(theta) * Math.sin(dec);
  return { ra: wrap((Math.atan2(a, b) + z) / rad), dec: Math.asin(Math.max(-1, Math.min(1, c))) / rad };
}

/** Local horizontal coordinates: east, north, and up. Longitude is positive east of Greenwich. */
export function horizontal(star: Pick<CatalogStar, "ra" | "dec">, observer: ObserverLocation, time: number) {
  validateObserver(observer);
  const h = (siderealTime(time) + observer.longitude - star.ra) * rad, latitude = observer.latitude * rad, dec = star.dec * rad;
  const east = -Math.cos(dec) * Math.sin(h);
  const north = Math.sin(dec) * Math.cos(latitude) - Math.cos(dec) * Math.cos(h) * Math.sin(latitude);
  const up = Math.sin(dec) * Math.sin(latitude) + Math.cos(dec) * Math.cos(h) * Math.cos(latitude);
  return { east, north, up, altitude: Math.asin(Math.max(-1, Math.min(1, up))) / rad };
}

/** A fixed north-facing view. Stars are too far away to move as the camera pans. */
export function projectSky(observer: ObserverLocation, time: number, width: number, height: number): SkyStar[] {
  validateObserver(observer); validateSkyTime(time);
  const elevation = 30 * rad, scale = height / (2 * Math.tan(60 * rad));
  const result: SkyStar[] = [];
  for (const star of starCatalog) {
    if (star.magnitude > skyConstants.maximumMagnitude) continue;
    const at = horizontal(precess(star, time), observer, time);
    const forward = at.north * Math.cos(elevation) + at.up * Math.sin(elevation);
    if (at.up <= 0 || forward <= 0) continue;
    const x = width / 2 + at.east * scale / forward;
    const y = height / 2 - (-at.north * Math.sin(elevation) + at.up * Math.cos(elevation)) * scale / forward;
    if (x < 0 || x > width || y < 0 || y > height) continue;
    result.push({ id: star.id, x, y, radius: Math.max(.55, 2.4 - star.magnitude * .32), opacity: Math.min(1, Math.max(.25, 1.1 - star.magnitude * .14)) });
  }
  return result;
}
