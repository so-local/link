"use client";

import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type RefObject } from "react";
import { backgroundDefaults, createField, createSingle, fieldPanOffset, groundPath, headRadius, pose, resolveBackground, resolveFlower, resolveScene, svgNumber as n, validateObserver, validateSkyTime, visibleBackground, type BackgroundSettings, type FlowerOptions, type ObserverLocation, type SceneSettings } from "@link-flowers/shared";
import { motionConstants as constants } from "@link-flowers/shared/settings";
import { animateScene } from "./controller";
import { SceneArt } from "./art";
import { BackgroundStyle } from "./background-style";
import { Stars } from "./stars";
import { useDarkAppearance } from "./color-scheme";

export interface FlowerProps {
  flower?: FlowerOptions;
  settings?: Partial<SceneSettings>;
  paused?: boolean;
  interactive?: boolean;
  pointerTarget?: RefObject<Element | null>;
  className?: string;
  style?: CSSProperties;
  title?: string;
  onMotionChange?: (running: boolean) => void;
}
export interface SingleFlowerProps extends FlowerProps { framing?: "head" | "full" }
export interface BackgroundProps extends FlowerProps, Partial<BackgroundSettings> { fixed?: boolean; pauseBelowTop?: boolean; observer?: ObserverLocation; time?: number }

export function FlowerScene({ flower: flowerOptions, settings: sceneOptions, paused = false, pauseBelowTop = true, interactive = true, pointerTarget, className, style, title, single = false, framing = "full", fixed = false, colorScheme = backgroundDefaults.colorScheme, panUp = backgroundDefaults.panUp, showClouds = backgroundDefaults.showClouds, showFlowers = backgroundDefaults.showFlowers, showStars = backgroundDefaults.showStars, observer, time, onMotionChange }: SingleFlowerProps & BackgroundProps & { single?: boolean }) {
  const background = resolveBackground({ colorScheme, panUp, showClouds, showFlowers, showStars });
  const dark = useDarkAppearance(colorScheme);
  const layers = visibleBackground(background, dark && !!observer);
  if (observer) validateObserver(observer);
  if (time !== undefined) validateSkyTime(time);
  const [running, setRunning] = useState(false);
  const flowerKey = JSON.stringify(flowerOptions ?? {}), sceneKey = JSON.stringify(sceneOptions ?? {});
  const flower = useMemo(() => resolveFlower(JSON.parse(flowerKey) as FlowerOptions), [flowerKey]);
  const settings = useMemo(() => resolveScene(JSON.parse(sceneKey) as Partial<SceneSettings>), [sceneKey]);
  const id = `flower-${useId().replace(/[^a-zA-Z0-9_-]/g, "")}`;
  const svg = useRef<SVGSVGElement>(null), clock = useRef({ time: 0 });
  const controller = useRef<ReturnType<typeof animateScene> | null>(null);
  const pausedRef = useRef(paused);
  const pauseBelowTopRef = useRef(pauseBelowTop);
  const [size, setSize] = useState({ width: constants.initialWidth as number, height: constants.initialHeight as number });
  const plants = useMemo(() => single ? createSingle(flower, settings) : createField(size.width, size.height, settings), [single, flower, settings, size]);
  // React's initial artwork stays immutable when the controller bends flowers.
  const animatedPlants = useMemo(() => plants.map(plant => ({ ...plant })), [plants]);
  const ground = useMemo(() => groundPath(plants, size.width, size.height, settings), [plants, size, settings]);
  const radius = headRadius(flower), headOnly = single && (framing === "head" || !flower.stem.enabled);
  const singleViewBox = useMemo(() => {
    if (headOnly) {
      const width = (radius + flower.canvas.padding) * 2 / Math.min(1, flower.canvas.flowerScale);
      return `${n(-width / 2 - flower.canvas.offsetX)} ${n(-width / 2 - flower.canvas.offsetY)} ${n(width)} ${n(width)}`;
    }
    const f = plants[0], tip = pose(f, 0, settings).tip;
    const motionRoom = f.length * .15 * settings.windStrength / 100;
    const padding = flower.canvas.padding + motionRoom;
    const left = Math.min(-f.length * .3, tip.x - radius) - padding;
    const right = Math.max(f.length * .3, tip.x + radius) + padding;
    const top = f.y + tip.y - radius - padding, bottom = f.y + padding;
    const zoom = Math.min(1, flower.canvas.flowerScale), width = (right - left) / zoom, height = (bottom - top) / zoom;
    return `${n((left + right - width) / 2 - flower.canvas.offsetX)} ${n((top + bottom - height) / 2 - flower.canvas.offsetY)} ${n(width)} ${n(height)}`;
  }, [headOnly, radius, plants, settings, flower]);

  // The server can't know the window, so a field's first drawing is at the
  // initial size, hidden. Before the browser paints after hydrating, the
  // scene takes its real size without transitions, then becomes visible
  // at the saved camera position without an entrance animation.
  const [shown, setShown] = useState(single);
  useLayoutEffect(() => {
    if (single) return;
    const { width, height } = svg.current!.getBoundingClientRect();
    if (width > 0 && height > 0) setSize(old => old.width === width && old.height === height ? old : { width, height });
  }, [single]);
  useEffect(() => {
    if (single) return;
    const frame = requestAnimationFrame(() => setShown(true));
    return () => cancelAnimationFrame(frame);
  }, [single]);

  useEffect(() => {
    if (single) return;
    const observer = new ResizeObserver(entries => {
      const { width, height } = entries[0].contentRect;
      if (width > 0 && height > 0) setSize(old => old.width === width && old.height === height ? old : { width, height });
    });
    observer.observe(svg.current!);
    return () => observer.disconnect();
  }, [single]);

  useEffect(() => {
    if (headOnly) return;
    const element = svg.current!;
    controller.current = animateScene(element, animatedPlants, settings, clock.current, interactive && !headOnly, pointerTarget?.current ?? (fixed ? document.documentElement : element), pausedRef.current, {
      pauseBelowTop: fixed && pauseBelowTopRef.current, flowers: single || layers.flowers, clouds: !single && layers.clouds,
      hasMotion: single || layers.flowers || layers.clouds || (layers.stars && time === undefined),
      onMotionChange: value => { setRunning(value); onMotionChange?.(value); },
    });
    return () => { controller.current?.dispose(); controller.current = null; };
  }, [animatedPlants, settings, interactive, pointerTarget, fixed, headOnly, single, layers.flowers, layers.clouds, layers.stars, observer, time, onMotionChange]);

  useEffect(() => { pausedRef.current = paused; controller.current?.setPaused(paused); }, [paused]);
  useEffect(() => { pauseBelowTopRef.current = pauseBelowTop; controller.current?.setPauseBelowTop(fixed && pauseBelowTop); }, [pauseBelowTop, fixed]);

  return <svg ref={svg} id={id} xmlns="http://www.w3.org/2000/svg" data-flower-scene={single ? "single" : "field"} data-color-scheme={single ? undefined : background.colorScheme} data-paused={paused} data-initializing={!shown} className={className}
    viewBox={single ? singleViewBox : `0 0 ${size.width} ${size.height}`} preserveAspectRatio={single ? "xMidYMid meet" : "none"} role={title ? "img" : undefined} aria-labelledby={title ? `${id}-title` : undefined} aria-hidden={title ? undefined : true}
    style={{ display: "block", width: "100%", height: "100%", overflow: "hidden", visibility: shown ? "visible" : "hidden", ...(fixed ? { position: "fixed", top: 0, left: 0, height: "100lvh", zIndex: -10, pointerEvents: "none" } : {}), ...style }}>
    {title && <title id={`${id}-title`}>{title}</title>}
    {!single && <BackgroundStyle id={id} />}
    <SceneArt id={id} flower={flower} settings={settings} plants={plants} ground={ground} width={size.width} height={size.height} single={single} headOnly={headOnly}
      showClouds={showClouds} showFlowers={showFlowers}
      stars={!single ? <Stars key="stars" observer={observer} time={time} width={size.width} height={size.height} running={running && layers.stars} visible={layers.stars} /> : undefined}
      panOffset={single ? 0 : fieldPanOffset(plants, size.height, settings, background.panUp)}
      panUp={single ? 0 : background.panUp} />
  </svg>;
}
