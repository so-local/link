import assert from "node:assert/strict";
import test from "node:test";
import { runInNewContext } from "node:vm";
import { renderToString } from "react-dom/server";
import { BackgroundBootstrap } from "./bootstrap";
import { BackgroundProvider, ManagedFlowerBackground } from "./preferences";
import { BackgroundControls } from "./controls";
import { appearanceScript, parsePreferences, preferenceDefaults, preferenceStorage } from "./preferences-storage";

function appearanceDocument(dataset: Record<string, string>, meta = { id: "", name: "", content: "" }) {
  const head = { appends: 0, appendChild(node: typeof meta) { assert.equal(node, meta); this.appends++; } };
  return { documentElement: { dataset }, head,
    getElementById: (id: string) => head.appends && id === meta.id ? meta : null,
    createElement: (tag: string) => { assert.equal(tag, "meta"); return meta; } };
}

test("saved appearance restores every control through the same parser before hydration", () => {
  for (const colorScheme of ["light", "dark", "system"] as const) {
    for (const panUp of [0, 50, 100]) for (const showClouds of [true, false]) for (const showFlowers of [true, false]) {
      for (const showStars of [true, false]) for (const paused of [true, false]) for (const pauseBelowTop of [true, false]) for (const interfaceHidden of [true, false]) {
        const saved = { colorScheme, panUp, showClouds, showFlowers, showStars, paused, pauseBelowTop, interfaceHidden, observer: { latitude: 0, longitude: 0, source: "ip" } };
        const raw = JSON.stringify(saved);
        assert.deepEqual(parsePreferences(raw, preferenceStorage), saved);
        for (const systemDark of [true, false]) {
          const dataset: Record<string, string> = {};
          runInNewContext(appearanceScript, {
            document: appearanceDocument(dataset),
            localStorage: { getItem: (key: string) => { assert.equal(key, preferenceStorage.key); return raw; } },
            matchMedia: () => ({ matches: systemDark }),
          }, { timeout: 1000 });
          assert.deepEqual(dataset, {
            backgroundColorScheme: colorScheme,
            theme: colorScheme === "system" ? (systemDark ? "dark" : "light") : colorScheme,
            backgroundPaused: String(paused), backgroundInterfaceHidden: String(interfaceHidden),
          });
        }
      }
    }
  }
});

test("invalid saved values fall back without exposing the stored value in warnings", () => {
  const invalid = ["{broken", "null", "[]", "0", ...[
    { colorScheme: "unknown" }, { panUp: -1 }, { panUp: 101 }, { panUp: null },
    { showClouds: "true" }, { showFlowers: 1 }, { showStars: null }, { paused: "false" }, { pauseBelowTop: "true" },
    { observer: [] }, { observer: { source: "ip", latitude: 91, longitude: 0 } },
    { observer: { source: "ip", latitude: 0, longitude: 181 } },
  ].map(change => JSON.stringify({ ...preferenceDefaults, ...change }))];
  for (const raw of invalid) {
    const dataset: Record<string, string> = {};
    const warnings: unknown[][] = [];
    runInNewContext(appearanceScript, {
      document: appearanceDocument(dataset), localStorage: { getItem: () => raw },
      console: { warn: (...args: unknown[]) => warnings.push(args) },
      matchMedia: () => ({ matches: false }),
    }, { timeout: 1000 });
    assert.equal(dataset.backgroundColorScheme, "system");
    assert.equal(dataset.theme, "light");
    assert.ok(warnings.every(args => args.length === 1 && args[0] === "Saved appearance could not be parsed"));
  }
});

test("blocked storage uses the default appearance and old non-IP locations are discarded", () => {
  const dataset: Record<string, string> = {};
  runInNewContext(appearanceScript, {
    document: appearanceDocument(dataset),
    localStorage: { getItem: () => { throw new Error("Storage denied"); } }, console: { warn: () => {} },
    matchMedia: () => ({ matches: false }),
  }, { timeout: 1000 });
  assert.equal(dataset.theme, "light");
  const saved = { ...preferenceDefaults, observer: { source: "other", latitude: 0, longitude: 0 } };
  assert.equal(parsePreferences(JSON.stringify(saved), preferenceStorage).observer, undefined);
  const withoutInterfaceHidden = { ...preferenceDefaults, interfaceHidden: undefined };
  assert.equal(parsePreferences(JSON.stringify(withoutInterfaceHidden), preferenceStorage).interfaceHidden, false);
  const beforeReadingPause = { ...preferenceDefaults, colorScheme: "dark", panUp: 100, paused: true, pauseBelowTop: undefined };
  assert.deepEqual(parsePreferences(JSON.stringify(beforeReadingPause), preferenceStorage), { ...beforeReadingPause, pauseBelowTop: true, observer: undefined });
});

test("managed backgrounds prerender a palette backdrop until saved settings are restored", () => {
  const html = renderToString(<><BackgroundBootstrap /><BackgroundProvider><ManagedFlowerBackground /></BackgroundProvider></>);
  assert.ok(html.includes('<script id="local-link-appearance">'));
  assert.ok(html.includes('<div class="flower-backdrop" aria-hidden="true"></div>'));
  assert.ok(!html.includes('data-flower-scene="field"'));
  assert.ok(!html.includes("data-appearance-changing"));
});

test("the manual motion button reflects the saved choice rather than live animation status", () => {
  const html = renderToString(<BackgroundProvider><BackgroundControls /></BackgroundProvider>);
  assert.ok(html.includes('aria-label="Pause Background Motion"'));
  assert.ok(html.includes('aria-label="Pause Below Top"'));
});

test("the safe area theme color follows saved appearance before hydration with one head node", () => {
  const head = renderToString(<BackgroundBootstrap />);
  const script = head.match(/<script id="local-link-appearance">([\s\S]*?)<\/script>/)?.[1];
  assert.ok(script);
  for (const colorScheme of ["light", "dark", "system"] as const) for (const systemDark of [false, true]) {
    const meta = { id: "", name: "", content: "" };
    const document = appearanceDocument({}, meta);
    const saved = { ...preferenceDefaults, colorScheme };
    const context = { document,
      localStorage: { getItem: () => JSON.stringify(saved) },
      matchMedia: () => ({ matches: systemDark }),
    };
    runInNewContext(script, context, { timeout: 1000 });
    assert.equal(meta.content, colorScheme === "dark" || (colorScheme === "system" && systemDark) ? "#000000" : "#6db9ed");
    assert.equal(meta.name, "theme-color");
    saved.colorScheme = meta.content === "#000000" ? "light" : "dark";
    runInNewContext(script, context, { timeout: 1000 });
    assert.equal(meta.content, saved.colorScheme === "dark" ? "#000000" : "#6db9ed");
    assert.equal(document.head.appends, 1);
  }
});
