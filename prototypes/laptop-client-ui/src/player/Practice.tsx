import { useLayoutEffect, useRef, useState } from "react";

const clamp = (value: number) => Math.min(1, Math.max(0, value));

// Only this focused, local picture can move the marker. A press is one
// step and a complete click is one placement. Nothing is held or queued.
export function Practice({ stop, exit }: { stop: () => void; exit: () => void }) {
  const picture = useRef<HTMLDivElement>(null);
  const track = useRef<HTMLSpanElement>(null);
  const [point, setPoint] = useState({ x: 0.5, y: 0.5 });

  useLayoutEffect(() => {
    const target = picture.current!;
    target.focus();
    if (document.activeElement !== target || !document.hasFocus() || document.hidden) {
      stop();
      return;
    }
    window.addEventListener("blur", stop);
    window.addEventListener("pagehide", stop);
    document.addEventListener("visibilitychange", stop);
    return () => {
      window.removeEventListener("blur", stop);
      window.removeEventListener("pagehide", stop);
      document.removeEventListener("visibilitychange", stop);
    };
  }, [stop]);

  return (
    <div
      className="sp-practice"
      ref={picture}
      role="application"
      tabIndex={-1}
      aria-label="Local practice picture"
      aria-describedby="sp-instructions"
      onBlur={stop}
      onKeyDown={(event) => {
        if (document.activeElement !== event.currentTarget || event.nativeEvent.isComposing) return;
        if (event.key === "Escape") {
          event.stopPropagation();
          event.preventDefault();
          exit();
          return;
        }
        if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
        const x = event.key === "ArrowRight" ? 1 : event.key === "ArrowLeft" ? -1 : 0;
        const y = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
        if (!x && !y) return;
        event.stopPropagation();
        event.preventDefault();
        if (!event.repeat) {
          setPoint((current) => ({ x: clamp(current.x + x / 32), y: clamp(current.y + y / 18) }));
        }
      }}
      onKeyUp={(event) => {
        if (["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(event.key)) event.stopPropagation();
      }}
      onClick={(event) => {
        const target = event.currentTarget;
        if (
          document.activeElement !== target ||
          event.button !== 0 ||
          !event.detail ||
          event.ctrlKey ||
          event.metaKey ||
          event.altKey ||
          event.shiftKey
        )
          return;
        event.stopPropagation();
        // The inset track keeps the entire ring visible at all four edges.
        const rect = track.current!.getBoundingClientRect();
        if (rect.width && rect.height)
          setPoint({
            x: clamp((event.clientX - rect.left) / rect.width),
            y: clamp((event.clientY - rect.top) / rect.height),
          });
      }}
    >
      <span ref={track} className="sp-track">
        <span className="sp-marker" style={{ left: point.x * 100 + "%", top: point.y * 100 + "%" }} />
      </span>
      <span className="sr-only" role="status">
        Marker {Math.round(point.x * 100)}% across, {Math.round(point.y * 100)}% down.
      </span>
    </div>
  );
}
