import { useCallback, useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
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

export function useControlBar(screen: RefObject<HTMLElement | null>, pinned: boolean) {
  const [visible, setVisible] = useState(true);
  const bar = useRef<HTMLDivElement>(null);
  const idle = useRef<number>(undefined);
  const pendingFocus = useRef<HTMLButtonElement | null>(null);
  useLayoutEffect(() => {
    if (visible && pendingFocus.current) {
      pendingFocus.current.focus();
      pendingFocus.current = null;
    }
  }, [visible]);
  const scheduleHide = useCallback(() => {
    window.clearTimeout(idle.current);
    if (pinned) return;
    idle.current = window.setTimeout(() => {
      // Mouse clicks also focus buttons. Keep actual keyboard navigation and
      // native popovers pinned, but release pointer focus before hiding.
      if (bar.current?.querySelector(":focus-visible, :popover-open")) return;
      if (bar.current?.contains(document.activeElement)) screen.current?.focus();
      setVisible(false);
    }, 5000);
  }, [pinned, screen]);

  useEffect(() => {
    scheduleHide();
    return () => window.clearTimeout(idle.current);
  }, [scheduleHide]);

  function reveal() {
    setVisible(true);
    scheduleHide();
  }
  function focusOnReveal(button: HTMLButtonElement | null) {
    if (visible) button?.focus();
    else pendingFocus.current = button;
    reveal();
  }
  return { visible: pinned || visible, bar, reveal, focusOnReveal, hide: () => setVisible(false) };
}
