import { useEffect, useMemo, useState } from "react";
import { projectSky, skyConstants, type ObserverLocation } from "@link-flowers/shared";
import { layerStyle } from "./layer-style";

export function Stars({ observer, time, width, height, running, visible }: { observer?: ObserverLocation; time?: number; width: number; height: number; running: boolean; visible: boolean }) {
  const [now, setNow] = useState<number | null>(null);
  useEffect(() => {
    if (time !== undefined || !observer) return;
    const update = () => setNow(Date.now());
    update();
    if (!running) return;
    const timer = setInterval(update, skyConstants.refreshTime);
    return () => clearInterval(timer);
  }, [time, observer, running]);
  const instant = time ?? now;
  const stars = useMemo(() => observer && instant !== null ? projectSky(observer, instant, width, height) : [], [observer, instant, width, height]);
  const shown = visible && !!observer && instant !== null;
  return <g data-stars="" data-sky-time={observer && instant !== null ? instant : undefined} style={{ ...layerStyle(shown), opacity: shown ? "var(--flowers-stars-opacity, 0)" : 0 }} fill="white">
    {stars.map(star => <circle key={star.id} data-star={star.id} cx={star.x} cy={star.y} r={star.radius} opacity={star.opacity} />)}
  </g>;
}
