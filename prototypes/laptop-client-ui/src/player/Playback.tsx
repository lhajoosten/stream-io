import { useCallback, useLayoutEffect, useRef, useState } from "react";
import { Icon } from "../Icon";
import { ThemePicker } from "../ThemePicker";
import { Diagnostics, useDiagnostics } from "../insights";
import { LocalVolume, usePlaybackOptions, VolumeSlider } from "../preferences/Playback";
import { Actions } from "../ui/Actions";
import { Button } from "../ui/Button";
import { Control, MarkControl, MotionControl, PracticeControl, SimulationCases } from "./Controls";
import { Practice } from "./Practice";
import { Scene } from "./Scene";
import { guardDoubleClick, guardRepeat } from "./Shared";
import { useControlBar, useFullscreen, useMotion } from "./usePlayback";
import type { PlayerProps, Reason } from ".";
import "./overlay.css";

type Menu = "settings" | "simulate";

export function Playback({
  prefs,
  insights,
  pcName = "Gaming PC",
  audioAllowed,
  inputAllowed,
  notices,
  stop,
}: PlayerProps & { stop: (reason: Reason) => void }) {
  const { player, fullscreen, denied, toggleFullscreen } = useFullscreen();
  const motion = useMotion(insights.record);
  const { audioStatus, quality, settings, warnings } = usePlaybackOptions(prefs, audioAllowed);
  const readings = useDiagnostics(insights.inspect);
  const screen = useRef<HTMLDivElement>(null);
  const diagnosticsButton = useRef<HTMLButtonElement>(null);
  const practiceButton = useRef<HTMLButtonElement>(null);
  const settingsButton = useRef<HTMLButtonElement>(null);
  const simulateButton = useRef<HTMLButtonElement>(null);
  const fullscreenButton = useRef<HTMLButtonElement>(null);
  const disconnectButton = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const touchStartedIdle = useRef(false);
  const revealedByTap = useRef(false);
  const [menu, setMenu] = useState<Menu | null>(null);
  const [practice, setPractice] = useState(false);
  const stopPractice = useCallback(() => setPractice(false), []);
  const { visible, bar, reveal, focusOnReveal, hide } = useControlBar(screen, !!menu || !!readings.live);

  useLayoutEffect(() => {
    screen.current?.focus();
  }, []);
  useLayoutEffect(() => {
    if (menu) panel.current?.focus();
  }, [menu]);

  function exitPractice() {
    stopPractice();
    focusOnReveal(practiceButton.current);
  }
  function toggleMenu(next: Menu) {
    stopPractice();
    setMenu(menu === next ? null : next);
  }
  function closeMenu() {
    setMenu(null);
    (menu === "simulate" ? simulateButton : settingsButton).current?.focus();
  }

  return (
    <section
      className="sp sp-live sp-play"
      ref={player}
      aria-labelledby="sp-title"
      data-idle={!visible || undefined}
      onPointerMove={(event) => {
        if (visible || event.pointerType !== "touch") reveal();
      }}
      onPointerDown={(event) => {
        if (event.pointerType === "touch") {
          // Keyboard navigation might reveal the bars before this finger lifts.
          if (event.isPrimary) touchStartedIdle.current = !visible;
          if (touchStartedIdle.current) return;
        }
        reveal();
        if (event.target instanceof Element && !event.target.closest(".sp-controls, .sp-practice, dialog")) {
          setMenu(null);
          screen.current?.focus();
        }
      }}
      onTouchEnd={(event) => {
        if (visible && !touchStartedIdle.current) return;
        // Consume an idle tap before the browser can synthesize a click on
        // a newly revealed button or move the practice ring.
        event.preventDefault();
        if (event.touches.length) return;
        revealedByTap.current = true;
        reveal();
      }}
      onClickCapture={(event) => {
        // Chromium counts the consumed tap in the next touch click's detail.
        const firstAction =
          revealedByTap.current &&
          event.nativeEvent instanceof PointerEvent &&
          event.nativeEvent.pointerType === "touch";
        revealedByTap.current = false;
        if (!firstAction) guardDoubleClick(event);
      }}
      onKeyDownCapture={(event) => {
        if (event.key === "Tab" && (!visible || event.target === screen.current)) {
          event.preventDefault();
          focusOnReveal(
            event.shiftKey ? disconnectButton.current : (practiceButton.current ?? simulateButton.current),
          );
        } else if (event.key !== "Escape") reveal();
      }}
      onKeyDown={(event) => {
        guardRepeat(event);
        if (event.key !== "Escape" || readings.live || player.current?.querySelector(":popover-open")) return;
        event.preventDefault();
        if (menu) closeMenu();
        else if (fullscreen) {
          // A delayed fullscreenchange must not override the next focus choice.
          focusOnReveal(fullscreenButton.current);
          void toggleFullscreen();
        } else {
          screen.current?.focus();
          hide();
        }
      }}
    >
      <div
        ref={screen}
        tabIndex={-1}
        role="group"
        aria-label="Simulated play"
        className="sp-screen absolute inset-0 grid place-items-center outline-none"
      >
        <Scene paused={motion.paused} onSample={motion.sample} />
        {practice && <Practice stop={stopPractice} exit={exitPractice} />}
      </div>
      <span className="sp-tag pointer-events-none inline-flex items-center gap-2">Simulated play</span>
      {!visible && (
        <Button
          className="sp-show sr-only focus:not-sr-only"
          onClick={() => focusOnReveal(practiceButton.current ?? simulateButton.current)}
        >
          Show controls
        </Button>
      )}
      <div
        ref={bar}
        inert={!visible}
        className="sp-controls pointer-events-none absolute inset-0"
        onFocus={reveal}
        onBlur={reveal}
      >
        <Actions className="sp-top">
          <div className="sp-source mr-auto">
            <div className="flex items-center gap-2">
              <h1 id="sp-title">{pcName}</h1>
              <span>{inputAllowed ? "Input approved" : "Input off at host"}</span>
              <span>{audioAllowed ? "Audio approved" : audioStatus}</span>
            </div>
            <p>{quality} requested · Actual profile unavailable</p>
          </div>
          {inputAllowed && (
            <PracticeControl
              ref={practiceButton}
              available={!menu && !readings.live}
              practicing={practice}
              onToggle={() => {
                if (practice) exitPractice();
                else setPractice(true);
              }}
            />
          )}
          <Control
            icon="experiment"
            label="Simulate"
            ref={simulateButton}
            aria-expanded={menu === "simulate"}
            aria-controls={menu === "simulate" ? "sp-simulations" : undefined}
            onClick={() => toggleMenu("simulate")}
          />
          <ThemePicker disabled={false} />
          <Control
            icon="stopSharing"
            className="sp-host-stop"
            label="Simulate host stop"
            caption
            onClick={() => stop("Host stopped sharing")}
          />
        </Actions>

        <Actions className="sp-bar">
          <MotionControl {...motion} />
          {audioAllowed && (
            <>
              <LocalVolume prefs={prefs} compact />
              <p role="status" className="sp-audio-status">
                {audioStatus}
              </p>
            </>
          )}
          <div className="flex-1" />
          <MarkControl elapsedMs={readings.mark?.elapsedMs} onMark={readings.markNow} />
          <Control
            icon="activity"
            label="Diagnostics"
            caption
            ref={diagnosticsButton}
            aria-haspopup="dialog"
            onClick={() => {
              stopPractice();
              setMenu(null);
              readings.open();
            }}
          />
          <Control
            icon="settings"
            label="Session settings"
            ref={settingsButton}
            aria-expanded={menu === "settings"}
            aria-controls={menu === "settings" ? "sp-settings" : undefined}
            onClick={() => toggleMenu("settings")}
          />
          <Control
            icon={fullscreen ? "exitFullscreen" : "fullscreen"}
            label={fullscreen ? "Exit fullscreen" : "Fullscreen"}
            ref={fullscreenButton}
            onClick={toggleFullscreen}
          />
          <Control
            icon="power"
            ref={disconnectButton}
            label="Disconnect"
            caption
            className="sp-disconnect"
            aria-describedby="sp-stop-note"
            onClick={() => stop("Disconnected")}
          />
          <span id="sp-stop-note" className="sp-stop-note">
            Disconnect ends sharing. Your game stays open.
          </span>
        </Actions>

        {menu && (
          <div
            key={menu}
            ref={panel}
            role="region"
            aria-labelledby="sp-menu-title"
            tabIndex={-1}
            className="sp-menu pref-session pointer-events-auto absolute overflow-auto rounded-2xl bg-panel"
          >
            <div className="sticky top-0 mb-2 flex items-center justify-between bg-panel">
              <h2 id="sp-menu-title" className="m-0 text-lg font-semibold">
                {menu === "settings" ? "Session settings" : "Simulate an interruption"}
              </h2>
              <Button
                variant="quiet"
                className="grid size-11 shrink-0 place-items-center rounded-full"
                aria-label="Close menu"
                onClick={closeMenu}
              >
                <Icon name="close" />
              </Button>
            </div>
            {menu === "settings" ? (
              <div id="sp-settings" className="grid gap-3">
                <p>Offline preview · No capture or remote control</p>
                {audioAllowed && (
                  <div className="sp-output">
                    <strong>Playback volume</strong>
                    <VolumeSlider prefs={prefs} />
                  </div>
                )}
                {settings}
              </div>
            ) : (
              <SimulationCases test={false} open stop={stop} />
            )}
          </div>
        )}
        <div className="sp-warnings absolute grid gap-2">
          {denied && (
            <p role="status">
              Fullscreen unavailable. Check your window permissions or press Escape to exit.
            </p>
          )}
          {notices}
          {warnings}
        </div>
      </div>
      {readings.live && (
        <Diagnostics
          readings={readings}
          onClose={() => {
            readings.close();
            diagnosticsButton.current?.focus();
          }}
        />
      )}
    </section>
  );
}
