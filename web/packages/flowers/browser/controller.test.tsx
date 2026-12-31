import assert from "node:assert/strict";
import test from "node:test";
import { createField, createSingle, flowerDefaults, sceneDefaults } from "@link-flowers/shared";
import { animateScene } from "./controller";

test("scroll pauses ease to rest and remain paused below the top; manual pause is independent", { timeout: 1000 }, () => {
  const saved = new Map<string, PropertyDescriptor | undefined>();
  const install = (name: string, value: unknown) => { saved.set(name, Object.getOwnPropertyDescriptor(globalThis, name)); Object.defineProperty(globalThis, name, { configurable: true, writable: true, value }); };
  class Element extends EventTarget { clientHeight = 720; scrollTop = 0; }
  const window = new EventTarget(), document = Object.assign(new EventTarget(), { hidden: false, documentElement: new Element(), body: new Element() });
  const media = Object.assign(new EventTarget(), { matches: false });
  let next = 0, now = 0;
  const frames = new Map<number, FrameRequestCallback>();
  const attributes = new Map<string, string>();
  const part = { setAttribute(name: string, value: string) { attributes.set(name, value); } };
  const group = { querySelector: () => part, querySelectorAll: () => [] };
  const svg = {
    dataset: {} as Record<string, string>,
    viewBox: { baseVal: { width: 1280, height: 720, x: 0, y: 0 } },
    getBoundingClientRect: () => ({ left: 0, top: 0, width: 1280, height: 720 }),
    querySelectorAll: () => [group], querySelector: () => null,
  };
  const step = () => { now += 16; const callbacks = [...frames.values()]; frames.clear(); callbacks.forEach(callback => callback(now)); };
  let dispose: (() => void) | undefined;
  try {
    install("Element", Element); install("window", window); install("document", document);
    install("scrollY", 0); install("innerHeight", 720);
    install("matchMedia", () => media);
    install("requestAnimationFrame", (callback: FrameRequestCallback) => { frames.set(++next, callback); return next; });
    install("cancelAnimationFrame", (id: number) => frames.delete(id));
    install("IntersectionObserver", class { observe() {} disconnect() {} });
    const clock = { time: 0 };
    const controller = animateScene(svg as unknown as SVGSVGElement, createSingle(flowerDefaults, sceneDefaults), sceneDefaults, clock, false, document.documentElement as unknown as HTMLElement, false, { pauseBelowTop: true, clouds: false });
    dispose = controller.dispose;
    step(); step(); assert.ok(clock.time > 0);
    Object.assign(globalThis, { scrollY: 800 }); window.dispatchEvent(new Event("scroll"));
    const slowing = clock.time; step(); step(); assert.ok(clock.time > slowing, "scroll pause eases instead of stopping in one frame");
    let lastStep = 16;
    for (let i = 0; i < 50; i++) {
      const before = clock.time; step();
      const elapsed = clock.time - before;
      assert.ok(elapsed <= lastStep + .000001, "the animation clock decelerates to rest");
      lastStep = elapsed;
    }
    const atRest = clock.time; step(); step(); assert.equal(clock.time, atRest); assert.equal(svg.dataset.motion, "paused");
    Object.assign(globalThis, { scrollY: 500 }); window.dispatchEvent(new Event("scroll"));
    step(); step(); assert.equal(clock.time, atRest); assert.equal(svg.dataset.motion, "paused");
    controller.setPaused(true); controller.setPaused(false);
    step(); step(); assert.equal(clock.time, atRest, "manual Play does not clear the reading pause");
    Object.assign(globalThis, { scrollY: 0 }); window.dispatchEvent(new Event("scroll"));
    step(); step(); assert.ok(clock.time > atRest); assert.equal(svg.dataset.motion, "playing");
    controller.setPaused(true);
    for (let i = 0; i < 50; i++) step();
    const manuallyPaused = clock.time;
    Object.assign(globalThis, { scrollY: 300 }); window.dispatchEvent(new Event("scroll"));
    step(); step(); assert.equal(clock.time, manuallyPaused);
    controller.setPaused(false); step(); step(); assert.equal(clock.time, manuallyPaused);
    controller.setPauseBelowTop(false); step(); step(); assert.ok(clock.time > manuallyPaused, "the reading pause can be turned off without scrolling to the top");
    controller.setPauseBelowTop(true);
    for (let i = 0; i < 50; i++) step();
    const readingAgain = clock.time;
    step(); step(); assert.equal(clock.time, readingAgain);
    Object.assign(globalThis, { scrollY: 0 }); window.dispatchEvent(new Event("scroll"));
    step(); step(); assert.ok(clock.time > readingAgain);
    media.matches = true; media.dispatchEvent(new Event("change"));
    const reduced = clock.time; step(); step(); assert.equal(clock.time, reduced);
    const reducedPose = attributes.get("transform");
    media.matches = false; media.dispatchEvent(new Event("change"));
    assert.equal(attributes.get("transform"), reducedPose, "resuming preserves the frozen pose");
    controller.dispose(); assert.equal(frames.size, 0);
  } finally {
    dispose?.();
    for (const [name, descriptor] of saved) { if (descriptor) Object.defineProperty(globalThis, name, descriptor); else Reflect.deleteProperty(globalThis, name); }
  }
});

for (const pointerType of ["mouse", "pen", "touch"]) test(`${pointerType} input moves flowers without changing cloud motion`, { timeout: 1000 }, () => {
  const saved = new Map<string, PropertyDescriptor | undefined>();
  const install = (name: string, value: unknown) => { saved.set(name, Object.getOwnPropertyDescriptor(globalThis, name)); Object.defineProperty(globalThis, name, { configurable: true, writable: true, value }); };
  class Element extends EventTarget { clientHeight = 720; scrollTop = 0; }
  const window = new EventTarget(), target = new Element();
  const document = Object.assign(new EventTarget(), { hidden: false, documentElement: target, body: new Element() });
  const media = Object.assign(new EventTarget(), { matches: false });
  const frames = new Map<number, FrameRequestCallback>();
  let next = 0, now = 0;
  const step = () => { now += 16; const callbacks = [...frames.values()]; frames.clear(); callbacks.forEach(callback => callback(now)); };
  const node = () => ({ attributes: new Map<string, string>(), setAttribute(name: string, value: string) { this.attributes.set(name, value); } });
  const make = () => {
    const stem = node(), head = node();
    const plant = { querySelector: (selector: string) => selector === "[data-stem]" ? stem : head, querySelectorAll: () => [] };
    const plants = [createField(1280, 720, sceneDefaults).find(f => f.homeX > 30 && f.homeX < 1250 && f.homeY > 30 && f.homeY < 690)!];
    const shape = node(), cloud = Object.assign(node(), {
      dataset: { cloudX: "100", cloudY: "50", cloudSkyY: "200", cloudScale: "1", cloudSpeed: "1", cloudPhase: "0", cloudPadding: "200" },
      querySelector: () => shape,
    });
    const sky = Object.assign(node(), { querySelectorAll: () => [cloud] });
    const svg = { dataset: {}, viewBox: { baseVal: { width: 1280, height: 720, x: 0, y: 0 } },
      getBoundingClientRect: () => ({ left: 0, right: 1280, top: 0, bottom: 720, width: 1280, height: 720 }),
      querySelectorAll: () => [plant], querySelector: (selector: string) => selector === "[data-sky]" ? sky : null };
    return { svg: svg as unknown as SVGSVGElement, sky, cloud, plants, stem };
  };
  const controllers: ReturnType<typeof animateScene>[] = [];
  try {
    install("Element", Element); install("window", window); install("document", document);
    install("scrollY", 0); install("innerHeight", 720); install("matchMedia", () => media);
    install("requestAnimationFrame", (callback: FrameRequestCallback) => { frames.set(++next, callback); return next; });
    install("cancelAnimationFrame", (id: number) => frames.delete(id));
    install("IntersectionObserver", class { observe() {} disconnect() {} });
    const pointed = make(), untouched = make();
    for (const [scene, interactive] of [[pointed, true], [untouched, false]] as const) {
      controllers.push(animateScene(scene.svg, scene.plants, sceneDefaults, { time: 0 }, interactive, target as unknown as HTMLElement, false, { clouds: true }));
    }
    step(); step();
    const before = pointed.cloud.attributes.get("transform");
    const input = { clientX: pointed.plants[0].homeX - 20, clientY: pointed.plants[0].homeY, pointerType, isPrimary: true };
    target.dispatchEvent(Object.assign(new Event("pointerdown"), input));
    target.dispatchEvent(Object.assign(new Event("pointermove"), input));
    for (let i = 0; i < 8; i++) step();
    assert.notEqual(pointed.cloud.attributes.get("transform"), before);
    assert.notEqual(pointed.stem.attributes.get("d"), untouched.stem.attributes.get("d"));
    assert.equal(pointed.sky.attributes.get("transform"), untouched.sky.attributes.get("transform"));
    assert.equal(pointed.cloud.attributes.get("transform"), untouched.cloud.attributes.get("transform"));
    if (pointerType === "touch") {
      const pressed = Math.abs(pointed.plants[0].pushX);
      target.dispatchEvent(Object.assign(new Event("pointerup"), input));
      for (let i = 0; i < 8; i++) step();
      const released = Math.abs(pointed.plants[0].pushX);
      assert.ok(released < pressed, "lifting the finger releases the flower");
      target.dispatchEvent(Object.assign(new Event("pointerdown"), { ...input, isPrimary: false }));
      target.dispatchEvent(Object.assign(new Event("pointermove"), { ...input, isPrimary: false }));
      for (let i = 0; i < 8; i++) step();
      assert.ok(Math.abs(pointed.plants[0].pushX) < released, "a second finger does not take over the gesture");
    }
  } finally {
    controllers.forEach(controller => controller.dispose());
    for (const [name, descriptor] of saved) { if (descriptor) Object.defineProperty(globalThis, name, descriptor); else Reflect.deleteProperty(globalThis, name); }
  }
});
