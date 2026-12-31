// The scene's vector artwork at one moment, with no state and no
// effects: what FlowerScene draws and then animates in a browser, and
// what a server draws once (HeadArt, a share card's sunflower, and
// LinkUpPicture, the readymade agent Link Up's picture).

import type { CSSProperties, ReactNode } from "react";
import { arc, arcPath, cloudPanOffset, createClouds, headRadius, leafPath, petalPaths, pose, resolveFlower, svgNumber as n, type FlowerSettings, type Plant, type SceneSettings } from "@link-flowers/shared";
import { motionConstants as constants, pictureConstants as picture } from "@link-flowers/shared/settings";
import { layerStyle } from "./layer-style";

export interface SceneArtProps {
  id: string;
  flower: FlowerSettings;
  settings: SceneSettings;
  plants: Plant[];
  ground: { d: string; horizon: number };
  width: number;
  height: number;
  single: boolean;
  headOnly: boolean;
  panOffset?: number;
  panUp?: number;
  showClouds?: boolean;
  showFlowers?: boolean;
  stars?: ReactNode;
}

/** WebKit animates a CSS transform, but snaps a changed SVG transform attribute. */
function panStyle(y: number, layer: CSSProperties = {}): CSSProperties {
  const pan = "transform var(--flowers-pan-time) ease-in-out";
  return { ...layer, transform: `translateY(${n(y)}px)`, transition: layer.transition ? `${pan}, ${layer.transition}` : pan };
}

/**
 * Vector structure for a scene, with the browser's optional star layer.
 * Standalone server artwork below remains plain SVG for share renderers.
 */
export function SceneArt({ id, flower, settings, plants, ground, width, height, single, headOnly, panOffset = 0, panUp = 0, showClouds = true, showFlowers = true, stars }: SceneArtProps) {
  const size = { width, height };
  const petals = petalPaths(flower);
  const radius = headRadius(flower);
  const overscan = settings.skyStrength + constants.skyDriftX + 45;
  return [
    <defs key="defs">
      <g id={`${id}-head`}>
        {petals.map((p, i) => <path key={i} d={p.d} fill={p.fill} />)}
        <circle r={flower.petals.centerRadius} fill={flower.center.color} stroke={flower.center.outlineColor} strokeWidth={flower.center.outlineWidth} />
      </g>
      {[0, 1].map(side => <path key={side} id={`${id}-leaf-${side}`} d={leafPath(flower, side)} fill={flower.leaves.color} />)}
      <linearGradient id={`${id}-sky`} x2="0" y2="1"><stop stopColor={`var(--flowers-sky-top, ${constants.skyTop})`} /><stop offset="1" stopColor={`var(--flowers-sky-bottom, ${constants.skyBottom})`} /></linearGradient>
      <linearGradient id={`${id}-ground`} gradientUnits="userSpaceOnUse" x1="0" x2="0" y1={n(ground.horizon)} y2={size.height}>
        <stop stopColor={`var(--flowers-ground-top, ${constants.groundTop})`} /><stop offset=".48" stopColor={`var(--flowers-ground-middle, ${constants.groundMiddle})`} /><stop offset="1" stopColor={`var(--flowers-ground-bottom, ${flower.stem.color})`} />
      </linearGradient>
    </defs>,
    !single && <rect key="sky" x={-overscan} y={-overscan} width={size.width + overscan * 2} height={size.height + overscan * 2} fill={`url(#${id}-sky)`} />,
    stars,
    !single && <g key="cloud-camera" data-cloud-layer="" style={layerStyle(showClouds)}>
      <g data-sky="">{createClouds(width, height, ground.horizon, settings.skyStrength).map((cloud, i) => <g key={i} data-cloud-camera="" style={panStyle(cloudPanOffset(cloud, panUp))}>
        <g data-cloud="" data-cloud-x={cloud.x} data-cloud-y={cloud.y} data-cloud-sky-y={cloud.skyY} data-cloud-scale={cloud.scale} data-cloud-speed={cloud.speed} data-cloud-phase={cloud.phase} data-cloud-padding={cloud.padding} transform={`translate(${n(cloud.x)} ${n(cloud.y)}) scale(${n(cloud.scale)})`} opacity="var(--flowers-cloud-opacity, .93)">
        <g data-cloud-shape="">
        <path d="M-152 22C-174 18-172-10-150-15C-145-42-109-52-88-33C-70-74-12-77 9-43C37-60 82-40 87-14C113-29 149-13 151 9C180 18 166 43 142 43H-132C-151 43-162 34-152 22Z" fill="var(--flowers-cloud, white)" />
        <path d="M-153 24C-95 8-61 44-7 25S78 9 115 29C132 35 148 31 166 24C163 36 153 43 142 43H-132C-143 43-154 37-153 24Z" fill="var(--flowers-cloud-shade, #dce8e1)" />
        </g>
        </g>
      </g>)}</g>
    </g>,
    single && !flower.canvas.transparent && <rect key="canvas" x="-10000" y="-10000" width="20000" height="20000" fill={flower.canvas.background} />,
    <g key="field" data-field={single ? undefined : ""} style={single ? undefined : panStyle(panOffset, layerStyle(showFlowers))}>
    {!single && <path data-ground="" d={ground.d} fill={`url(#${id}-ground)`} />}
    <g data-plants="" style={single ? undefined : { filter: "var(--flowers-plant-filter, none)" }}>{plants.map((f, i) => {
      const at = pose(f, 0, settings), ratio = f.headSize / (radius * 2);
      return <g key={i} data-plant="" transform={headOnly ? undefined : `translate(${n(f.x)} ${n(f.y)}) scale(${n(f.scale)})`}>
        <path data-stem="" d={arcPath(at.length, at.bend)} fill="none" stroke={flower.stem.color} strokeWidth={f.thickness} strokeLinecap="round" display={headOnly || !flower.stem.enabled ? "none" : undefined} />
        {flower.leaves.enabled && [0, 1].map(j => {
          const u = f.leafPositions[j], p = arc(at.length, at.bend, u);
          return <use key={j} data-leaf="" href={`#${id}-leaf-${j}`} display={headOnly ? "none" : undefined} transform={`translate(${n(p.x)} ${n(p.y)}) rotate(${n(at.bend * u / constants.radians)}) scale(${j ? -1 : 1} 1) rotate(${n(f.leafAngles[j])}) scale(${n(f.leafScales[j])})`} />;
        })}
        <g data-head="" transform={headOnly ? undefined : `translate(${n(at.tip.x)} ${n(at.tip.y)}) rotate(${n(at.angle)})`}>
          <use href={`#${id}-head`} transform={`scale(${n(ratio)})`} />
        </g>
      </g>;
    })}</g></g>,
  ];
}

/** One sunflower's head, `size` pixels square, at rest: a whole SVG a server can draw, as a share card does. */
export function HeadArt({ size }: { size: number }) {
  const flower = resolveFlower();
  const petals = petalPaths(flower);
  const half = headRadius(flower) + flower.canvas.padding;
  return <svg xmlns="http://www.w3.org/2000/svg" viewBox={`${n(-half)} ${n(-half)} ${n(half * 2)} ${n(half * 2)}`} width={size} height={size}>
    {petals.map((p, i) => <path key={i} d={p.d} fill={p.fill} />)}
    <circle r={flower.petals.centerRadius} fill={flower.center.color} stroke={flower.center.outlineColor} strokeWidth={flower.center.outlineWidth} />
  </svg>;
}

/** Link Up's picture: the sunflower's head on Link Up's sky blue, in the readymade agents' picture style, which its file in the agent's folder holds. */
export function LinkUpPicture() {
  const flower = resolveFlower();
  const petals = petalPaths(flower);
  const scale = picture.headRadius / headRadius(flower);
  return <svg xmlns="http://www.w3.org/2000/svg" viewBox={`0 0 ${picture.size} ${picture.size}`}>
    <rect width={picture.size} height={picture.size} fill={picture.sky} />
    <g transform={`translate(${picture.size / 2} ${picture.size / 2}) scale(${picture.drawing}) translate(${-picture.size / 2} ${-picture.size / 2})`}>
      <ellipse cx={picture.size / 2} cy={picture.shadowY} rx={picture.shadowWidth} ry={picture.shadowHeight} fill={picture.shade} opacity={picture.shadowOpacity} />
      <g transform={`translate(${picture.size / 2} ${picture.headY}) scale(${n(scale)})`}>
        {petals.map((p, i) => <path key={i} d={p.d} fill={p.fill} />)}
        <circle r={flower.petals.centerRadius} fill={flower.center.color} stroke={flower.center.outlineColor} strokeWidth={flower.center.outlineWidth} />
      </g>
    </g>
  </svg>;
}
