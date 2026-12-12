import { useEffect, useLayoutEffect, useRef } from "react";
import { Landscape } from "../Landscape";
import { pictureBounds } from "./Shared";

const embeddedLandscape = { active: true, className: "static" };

// A local illustration. Each report counts distinct positions written to the
// DOM, never decoded, presented or physically displayed video frames.
export function Scene({
  paused,
  onSample,
}: {
  paused: boolean;
  onSample: (updates: number, elapsedMs: number, interval: number) => void;
}) {
  const flock = useRef<SVGGElement>(null);
  const updates = useRef(0);
  const progress = useRef(0);

  useEffect(() => {
    const start = performance.now();
    let last = start;
    const timer = window.setInterval(() => {
      const now = performance.now();
      onSample(updates.current, now - start, now - last);
      last = now;
      updates.current = 0;
    }, 1000);
    return () => window.clearInterval(timer);
  }, [onSample]);

  useLayoutEffect(() => {
    const group = flock.current;
    if (!group || paused) return;
    let frame: number;
    let previous = performance.now();
    function fly(now: number) {
      // Bound the step after tab suspension and resume at the same place.
      progress.current += Math.max(0, Math.min(64, now - previous));
      previous = now;
      const t = progress.current * 0.001;
      const x = ((380 + t * 96) % 1520) - 80;
      const y = 176 + 43 * Math.sin(t * 0.81);
      flock.current?.setAttribute("transform", `translate(${x} ${y}) rotate(${18 * Math.cos(t * 0.81)})`);
      updates.current++;
      frame = requestAnimationFrame(fly);
    }
    frame = requestAnimationFrame(fly);
    return () => cancelAnimationFrame(frame);
  }, [paused]);

  return (
    <svg
      className={`sp-picture ${pictureBounds} forced-color-adjust-none`}
      aria-hidden="true"
      viewBox="0 0 1280 720"
      preserveAspectRatio="xMidYMid meet"
    >
      <Landscape {...embeddedLandscape} />
      <defs>
        <path
          id="sp-swift"
          d="M-30-13Q-10-12 0-3L7-6L14-4L8-2Q16-9 31-8Q18-6 7 3L-2 5L-14 11L-8 4L-18 5L-6 0Q-16-9-30-13Z"
        />
      </defs>
      <g ref={flock} transform="translate(300 176)" fill="var(--forest)">
        <use href="#sp-swift" />
        <use href="#sp-swift" transform="translate(-68 -32) scale(.66)" />
        <use href="#sp-swift" transform="translate(-108 4) scale(.52)" />
        <use href="#sp-swift" transform="translate(-56 34) scale(.8)" />
        <use href="#sp-swift" transform="translate(-132 54) scale(.46)" />
      </g>
    </svg>
  );
}
