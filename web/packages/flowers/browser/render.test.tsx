import assert from "node:assert/strict";
import test from "node:test";
import { renderToString } from "react-dom/server";
import { readFileSync } from "node:fs";
import { FlowerBackground, FlowerSvg } from "./index";
import { linkUpPicture, linkUpPicturePath } from "./picture-file";

test("both components prerender as vector artwork with no editor or raster assets", () => {
  const html = renderToString(<><FlowerSvg title="Sunflower" /><FlowerBackground fixed={false} /></>);
  assert.equal((html.match(/<svg /g) ?? []).length, 2);
  assert.equal((html.match(/data-plant=""/g) ?? []).length, 37);
  assert.ok(html.includes("<defs>"));
  assert.ok(html.includes("<use "));
  assert.ok(html.includes("<title"));
  assert.ok(!/<(image|img|canvas|iframe|input|button)\b/.test(html));
});

test("multiple instances have self-contained definitions and honor count and color props", () => {
  const html = renderToString(<><FlowerBackground settings={{ flowerCount: 8 }} /><FlowerSvg framing="head" flower={{ petals: { innerColor: "#112233" } }} /></>);
  const ids = [...html.matchAll(/\bid="([^"]+)"/g)].map(m => m[1]);
  assert.equal(new Set(ids).size, ids.length);
  for (const [, target] of html.matchAll(/(?:href="#|url\(#)([^"\)]+)/g)) assert.ok(ids.includes(target), target);
  assert.equal((html.match(/data-plant=""/g) ?? []).length, 9);
  assert.ok(html.includes('fill="#112233"'));
});

test("Link Up's picture in its agent's folder is the sunflower's head (npm run picture writes it)", () => {
  const svg = linkUpPicture();
  assert.equal(readFileSync(linkUpPicturePath, "utf8"), svg);
  assert.ok(svg.length < 4096, `${svg.length} bytes`);
  assert.ok(!/<(text|style|image|script|filter)\b/.test(svg));
});

test("background themes and camera views prerender independently and keep reduced motion rules", () => {
  const html = renderToString(<><FlowerBackground colorScheme="dark" panUp={100} /><FlowerBackground colorScheme="system" /><FlowerBackground colorScheme="light" /></>);
  assert.equal((html.match(/data-flower-scene="field"/g) ?? []).length, 3);
  for (const theme of ["light", "dark", "system"]) assert.ok(html.includes(`data-color-scheme="${theme}"`));
  assert.ok(html.includes("prefers-color-scheme: dark"));
  assert.ok(html.includes("prefers-reduced-motion: reduce"));
  const offsets = [...html.matchAll(/data-field="" style="[^"]*transform:translateY\(([\d.]+)px\)/g)].map(match => Number(match[1]));
  assert.ok(offsets[0] >= 590);
  assert.deepEqual(offsets.slice(1), [0, 0]);
});

test("fields measure in place without an initial field fade or camera transition", () => {
  const html = renderToString(<FlowerBackground colorScheme="dark" panUp={100} />);
  assert.ok(html.includes('data-initializing="true"'));
  assert.ok(html.includes('visibility:hidden'));
  assert.ok(html.includes('[data-initializing="true"] { --flowers-pan-time: 0ms;'));
  assert.ok(html.includes('--flowers-pan-time: 900ms;'));
  assert.ok(!html.includes('opacity:0;transition:opacity'));
});

test("panning leaves the stars where they are", () => {
  const stars = (panUp: number) => renderToString(<FlowerBackground colorScheme="dark" panUp={panUp} observer={{ latitude: 0, longitude: 0 }} time={Date.UTC(2026, 11, 18)} />).match(/<g data-stars.*?<\/g>/)![0];
  assert.ok(stars(0).includes("<circle"));
  for (const panUp of [50, 100]) assert.equal(stars(panUp), stars(0));
});

test("panning moves layers by CSS, which every browser can animate", () => {
  const html = renderToString(<FlowerBackground panUp={100} />);
  for (const layer of ["data-field", "data-cloud-camera"]) {
    const tag = html.match(new RegExp(`<g ${layer}=""[^>]*>`))![0];
    assert.match(tag, /[";]transform:translateY\(/);
    assert.match(tag, /transition:transform /);
    assert.doesNotMatch(tag, / transform="/);
  }
});
