import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { Insights } from "../insights";

export function useMotion(record: Insights["record"]) {
  const [paused, setPaused] = useState(() => matchMedia("(prefers-reduced-motion: reduce)").matches);
  const [rate, setRate] = useState<number>();

  const sample = useCallback(
    (updates: number, elapsedMs: number, interval: number) => {
      record({ elapsedMs, presented: updates });
      setRate(interval > 0 ? Math.round((updates * 1000) / interval) : undefined);
    },
    [record],
  );

  useLayoutEffect(() => {
    const motion = matchMedia("(prefers-reduced-motion: reduce)");
    const reduce = () => {
      if (motion.matches) setPaused(true);
    };
    motion.addEventListener("change", reduce);
    return () => motion.removeEventListener("change", reduce);
  }, []);

  function toggleMotion() {
    setPaused((value) => !value);
    setRate(undefined);
  }
  return { paused, rate, toggleMotion, sample };
}

export function useFullscreen() {
  const player = useRef<HTMLElement>(null);
  const fullscreenButton = useRef<HTMLButtonElement>(null);
  const [fullscreen, setFullscreen] = useState(false);
  const [denied, setDenied] = useState(false);
  useEffect(() => {
    const changed = () => {
      setFullscreen(document.fullscreenElement === player.current);
      fullscreenButton.current?.focus();
    };
    document.addEventListener("fullscreenchange", changed);
    return () => document.removeEventListener("fullscreenchange", changed);
  }, []);

  async function toggleFullscreen() {
    try {
      if (document.fullscreenElement === player.current) await document.exitFullscreen();
      else await player.current?.requestFullscreen();
      setDenied(false);
    } catch {
      setDenied(true);
    }
  }

  return { player, fullscreenButton, fullscreen, denied, toggleFullscreen };
}

export function useControlBar(pinned: boolean, scrollIntoView: boolean) {
  const [visible, setVisible] = useState(true);
  const bar = useRef<HTMLDivElement>(null);
  const idle = useRef<number>(undefined);
  const scheduleHide = useCallback(() => {
    window.clearTimeout(idle.current);
    if (pinned) return;
    idle.current = window.setTimeout(() => {
      if (!bar.current?.contains(document.activeElement)) setVisible(false);
    }, 5000);
  }, [pinned]);

  useEffect(() => {
    scheduleHide();
    return () => window.clearTimeout(idle.current);
  }, [scheduleHide]);

  useEffect(() => {
    if (scrollIntoView) bar.current?.scrollIntoView({ block: "nearest" });
  }, [scrollIntoView]);

  function reveal() {
    setVisible(true);
    scheduleHide();
  }
  return { visible: pinned || visible, bar, reveal, hide: () => setVisible(false) };
}
