import { arc, arcPath, cloudConstants, cloudPulse, cloudX, type CloudLayout, type SceneSettings } from "@link-flowers/shared";
import { pose, updateInteraction, type Plant, type Pointer } from "@link-flowers/shared";
import { motionConstants as constants } from "@link-flowers/shared/settings";

export interface AnimationClock { time: number }

/**
 * Owns SVG attributes only. React owns the scene structure and settings.
 * Manual pause and the optional reading pause ease the shared clock to
 * rest. Device, visibility and offscreen limits stop work immediately.
 */
export function animateScene(svg: SVGSVGElement, plants: Plant[], settings: SceneSettings, clock: AnimationClock, interactive: boolean, target: Element, paused: boolean, options: { pauseBelowTop?: boolean; onMotionChange?: (running: boolean) => void; flowers?: boolean; clouds?: boolean; hasMotion?: boolean } = {}) {
  const media = matchMedia("(prefers-reduced-motion: reduce)");
  const pointer: Pointer = { active: false, x: 0, y: 0, skyX: 0, skyY: 0 };
  const parts = [...svg.querySelectorAll<SVGGElement>("[data-plant]")].map(group => ({
    stem: group.querySelector<SVGPathElement>("[data-stem]")!,
    head: group.querySelector<SVGGElement>("[data-head]")!,
    leaves: [...group.querySelectorAll<SVGUseElement>("[data-leaf]")],
  }));
  const sky = options.clouds === false ? null : svg.querySelector<SVGGElement>("[data-sky]");
  const clouds = sky ? [...sky.querySelectorAll<SVGGElement>("[data-cloud]")].map(group => ({
    group, shape: group.querySelector<SVGGElement>("[data-cloud-shape]")!,
    layout: { x: Number(group.dataset.cloudX), y: Number(group.dataset.cloudY), skyY: Number(group.dataset.cloudSkyY), scale: Number(group.dataset.cloudScale), speed: Number(group.dataset.cloudSpeed), phase: Number(group.dataset.cloudPhase), padding: Number(group.dataset.cloudPadding) } satisfies CloudLayout,
  })) : [];
  const field = svg.querySelector<SVGGElement>("[data-field]");
  const interactionPlants = options.flowers === false ? [] : plants;
  let frame = 0, previous: number | undefined, visible = true, disposed = false;
  let pauseBelowTop = options.pauseBelowTop ?? false, belowTop = scrollY > 0, lastRunning: boolean | undefined;
  const scrollers = new Set<Element>();
  let speed = !media.matches && !paused && !(pauseBelowTop && belowTop) ? 1 : 0;
  let fromSpeed = speed, targetSpeed = speed, easingTime = 0;
  const continuous = (options.flowers !== false && parts.length > 0) || !!sky;
  const reportMotion = (running: boolean) => {
    svg.dataset.motion = running ? "playing" : "paused";
    if (running !== lastRunning) { lastRunning = running; options.onMotionChange?.(running); }
  };
  let bounds = svg.getBoundingClientRect();
  const refreshBounds = () => { bounds = svg.getBoundingClientRect(); };
  const clearPointer = () => { pointer.active = false; };
  const move = (event: Event) => {
    const e = event as PointerEvent;
    if (!interactive || options.flowers === false || media.matches || paused || (pauseBelowTop && belowTop) || e.isPrimary === false) return;
    const box = svg.viewBox.baseVal;
    const scale = Math.min(bounds.width / box.width, bounds.height / box.height);
    const left = bounds.left + (bounds.width - box.width * scale) / 2;
    const top = bounds.top + (bounds.height - box.height * scale) / 2;
    pointer.x = (e.clientX - left) / scale + box.x; pointer.y = (e.clientY - top) / scale + box.y;
    pointer.active = e.clientX >= bounds.left && e.clientX <= bounds.right && e.clientY >= bounds.top && e.clientY <= bounds.bottom;
  };
  const release = (event: Event) => { if ((event as PointerEvent).pointerType === "touch") clearPointer(); };
  const render = (time: number) => {
    for (let i = 0; options.flowers !== false && i < plants.length; i++) {
      const f = plants[i], elements = parts[i], at = pose(f, time, settings);
      elements.stem.setAttribute("d", arcPath(at.length, at.bend));
      elements.head.setAttribute("transform", `translate(${at.tip.x} ${at.tip.y}) rotate(${at.angle})`);
      for (let j = 0; j < elements.leaves.length; j++) {
        const u = f.leafPositions[j], p = arc(at.length, at.bend, u);
        elements.leaves[j].setAttribute("transform", `translate(${p.x} ${p.y}) rotate(${at.bend * u / constants.radians}) scale(${j ? -1 : 1} 1) rotate(${f.leafAngles[j]}) scale(${f.leafScales[j]})`);
      }
    }
    if (sky) {
      const drift = (1 - Math.cos(time / constants.skyPeriod * Math.PI * 2)) / 2;
      sky.setAttribute("transform", `translate(0 ${drift * constants.skyDriftY})`);
      const width = svg.viewBox.baseVal.width;
      for (const cloud of clouds) {
        const at = cloud.layout, pulse = cloudPulse(time, at.phase);
        cloud.group.setAttribute("transform", `translate(${cloudX(at, width, time)} ${at.y}) scale(${at.scale})`);
        cloud.shape.setAttribute("transform", `scale(${1 + pulse * cloudConstants.breathX} ${1 - pulse * cloudConstants.breathY})`);
      }
    }
  };
  const tick = (now: number) => {
    frame = 0;
    const dt = previous === undefined ? 0 : Math.min(constants.maxFrame, now - previous);
    previous = now;
    const before = speed;
    easingTime = Math.min(constants.pauseTime, easingTime + dt);
    const progress = easingTime / constants.pauseTime;
    speed = fromSpeed + (targetSpeed - fromSpeed) * progress * progress * (3 - 2 * progress);
    const step = dt * (before + speed) / 2;
    clock.time += step;
    const box = svg.viewBox.baseVal;
    // Flower input follows the displayed field during its camera transition.
    const fieldOffsetY = pointer.active && field ? (field.getCTM()?.f ?? 0) / (svg.getCTM()?.d || 1) : 0;
    updateInteraction(interactionPlants, pointer, step, box.width, box.height, settings, fieldOffsetY);
    render(clock.time);
    if (speed > 0 || targetSpeed > 0) frame = requestAnimationFrame(tick);
    else { previous = undefined; reportMotion(false); }
  };
  const sync = () => {
    if (disposed) return;
    const allowed = !media.matches && !document.hidden && visible && options.hasMotion !== false;
    const nextSpeed = allowed && !paused && !(pauseBelowTop && belowTop) ? 1 : 0;
    if (!allowed) {
      if (frame) cancelAnimationFrame(frame);
      frame = 0; previous = undefined;
      speed = fromSpeed = targetSpeed = 0;
      clearPointer();
    } else if (nextSpeed !== targetSpeed) {
      fromSpeed = speed; targetSpeed = nextSpeed; easingTime = 0;
    }
    reportMotion(allowed && (continuous ? speed > 0 || targetSpeed > 0 : nextSpeed > 0));
    if (allowed && continuous && !frame && (speed > 0 || targetSpeed > 0)) {
      previous = undefined;
      frame = requestAnimationFrame(tick);
    }
  };
  const visibility = () => { clearPointer(); sync(); };
  const observer = new IntersectionObserver(entries => { visible = entries[0].isIntersecting; sync(); });
  observer.observe(svg);
  target.addEventListener("pointermove", move, { passive: true });
  target.addEventListener("pointerdown", move, { passive: true });
  target.addEventListener("pointerup", release, { passive: true });
  target.addEventListener("pointerleave", clearPointer);
  target.addEventListener("pointercancel", clearPointer);
  window.addEventListener("blur", clearPointer);
  window.addEventListener("resize", refreshBounds, { passive: true });
  const scroll = (event: Event) => {
    refreshBounds();
    const el = event.target instanceof Element ? event.target : null;
    if (el && el !== document.documentElement && el !== document.body) {
      if (el.clientHeight < innerHeight / 2) return;
      scrollers.add(el);
    }
    for (const scroller of scrollers) if (scroller.isConnected === false) scrollers.delete(scroller);
    const now = scrollY > 0 || [...scrollers].some(scroller => scroller.scrollTop > 0);
    if (now !== belowTop) { belowTop = now; clearPointer(); sync(); }
  };
  window.addEventListener("scroll", scroll, { passive: true, capture: true });
  document.addEventListener("visibilitychange", visibility);
  media.addEventListener("change", sync);
  render(clock.time);
  sync();
  return {
    setPaused(value: boolean) { paused = value; clearPointer(); sync(); },
    setPauseBelowTop(value: boolean) { pauseBelowTop = value; clearPointer(); sync(); },
    dispose() {
      disposed = true; if (frame) cancelAnimationFrame(frame);
      observer.disconnect();
      target.removeEventListener("pointermove", move);
      target.removeEventListener("pointerdown", move);
      target.removeEventListener("pointerup", release);
      target.removeEventListener("pointerleave", clearPointer);
      target.removeEventListener("pointercancel", clearPointer);
      window.removeEventListener("blur", clearPointer);
      window.removeEventListener("resize", refreshBounds);
      window.removeEventListener("scroll", scroll, true);
      document.removeEventListener("visibilitychange", visibility);
      media.removeEventListener("change", sync);
    },
  };
}
