import assert from "node:assert/strict";
import test from "node:test";
import { horizontal, precess, projectSky, siderealTime, starCatalog, validateObserver, validateSkyTime } from "./sky";

const j2000 = Date.UTC(2000, 0, 1, 12);

test("sidereal time agrees with J2000 and Meeus's 1987 worked example", () => {
  assert.ok(Math.abs(siderealTime(j2000) - 280.46061837) < 1e-8);
  const time = Date.UTC(1987, 3, 10, 19, 21);
  assert.ok(Math.abs(siderealTime(time) - 128.7378734) < .00001);
  const at = horizontal({ ra: 347.3193375, dec: -6.7198917 }, { latitude: 38.9213889, longitude: -77.0655556 }, time);
  assert.ok(Math.abs(at.altitude - 15.1249) < .001);
});

test("the CC0 catalogue retains real stellar coordinates and valid unique records", () => {
  assert.equal(starCatalog.length, 2871);
  assert.equal(new Set(starCatalog.map(star => star.id)).size, starCatalog.length);
  for (const star of starCatalog) {
    assert.ok(star.id > 0 && star.ra >= 0 && star.ra < 360 && Math.abs(star.dec) <= 90 && star.magnitude <= 5.5);
    assert.ok(Object.values(star).every(Number.isFinite));
  }
  const sirius = starCatalog.find(star => star.id === 32349)!;
  assert.equal(sirius.ra, 101.288541);
  assert.equal(sirius.dec, -16.713143);
  assert.equal(sirius.motionEpoch, 1991.25);
});

test("the drawn sky omits faint stars while retaining bright constellation stars", () => {
  const byId = new Map(starCatalog.map(star => [star.id, star]));
  const stars = projectSky({ latitude: 0, longitude: 0 }, Date.UTC(2026, 11, 18), 1280, 720);
  assert.ok(stars.length > 100);
  for (const star of stars) assert.ok(byId.get(star.id)!.magnitude <= 4.5, `Faint star ${star.id}`);
});

test("proper motion uses the catalogue's 1991.25 epoch independently of J2000 precession", () => {
  const sirius = starCatalog.find(star => star.id === 32349)!;
  const at = precess(sirius, j2000);
  const years = 8.75;
  assert.ok(Math.abs(at.ra - (sirius.ra + sirius.pmRA * years / (3600000 * Math.cos(sirius.dec * Math.PI / 180)))) < 1e-10);
  assert.ok(Math.abs(at.dec - (sirius.dec + sirius.pmDec * years / 3600000)) < 1e-10);
  assert.ok(Math.abs(at.dec - sirius.dec) > .002);
});

test("latitude controls the visible pole and longitude controls stellar transit", () => {
  const polaris = starCatalog.find(star => star.id === 11767)!;
  assert.ok(Math.abs(horizontal(polaris, { latitude: 90, longitude: 0 }, j2000).altitude - 89.264138) < .000001);
  assert.ok(horizontal(polaris, { latitude: -90, longitude: 0 }, j2000).altitude < -89);
  const star = { ra: siderealTime(j2000), dec: 0 };
  assert.ok(Math.abs(horizontal(star, { latitude: 0, longitude: 0 }, j2000).altitude - 90) < .00001);
  assert.ok(horizontal(star, { latitude: 0, longitude: 180 }, j2000).altitude < -89.99);
});

test("time of day, season, and location change the real sky", () => {
  const observer = { latitude: 40.7, longitude: -74 }, time = Date.UTC(2026, 11, 18, 2);
  const baseline = projectSky(observer, time, 1280, 720);
  for (const [at, date] of [[observer, time + 6 * 3600000], [observer, Date.UTC(2026, 5, 18, 2)], [{ latitude: -33.9, longitude: 151.2 }, time]] as const) {
    assert.notDeepEqual(projectSky(at, date, 1280, 720), baseline);
  }
  for (const star of baseline) assert.ok(star.x >= 0 && star.x <= 1280 && star.y >= 0 && star.y <= 720);
  const current = precess(starCatalog.find(star => star.id === 32349)!, time);
  assert.notEqual(current.ra, starCatalog.find(star => star.id === 32349)!.ra);
});

test("invalid location and unsupported dates are refused rather than inventing a sky", () => {
  for (const latitude of [-91, 91, NaN]) assert.throws(() => validateObserver({ latitude, longitude: 0 }), RangeError);
  assert.throws(() => validateObserver({ latitude: 0, longitude: 181 }), RangeError);
  for (const time of [NaN, Infinity, Date.UTC(1800, 0, 1), Date.UTC(2200, 0, 1)]) assert.throws(() => validateSkyTime(time), RangeError);
});

test("Orion's bright stars and belt form a visible winter pattern at a southern reference", () => {
  const observer = { latitude: -30, longitude: 0 }, time = Date.UTC(2026, 11, 18);
  const stars = projectSky(observer, time, 1280, 720);
  const ids = [24436, 25336, 25930, 26311, 26727, 27366, 27989];
  for (const id of ids) assert.ok(stars.some(star => star.id === id), `Missing Orion star ${id}`);
  const [mintaka, alnilam, alnitak] = [25930, 26311, 26727].map(id => stars.find(star => star.id === id)!);
  const first = { x: alnilam.x - mintaka.x, y: alnilam.y - mintaka.y };
  const second = { x: alnitak.x - alnilam.x, y: alnitak.y - alnilam.y };
  const lengths = Math.hypot(first.x, first.y) * Math.hypot(second.x, second.y);
  assert.ok(first.x * second.x + first.y * second.y > 0);
  assert.ok(Math.abs(first.x * second.y - first.y * second.x) / lengths < .3);
  const later = projectSky(observer, time + 12 * 3600000, 1280, 720);
  for (const id of ids) assert.ok(!later.some(star => star.id === id));
});
