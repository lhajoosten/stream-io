import { useCallback, useLayoutEffect, useRef, useState } from "react";
import { Icon } from "../Icon";
import { ThemePicker } from "../ThemePicker";
import { Diagnostics, useDiagnostics } from "../insights";
import { LocalVolume, usePlaybackOptions, VolumeSlider } from "../preferences/Playback";
import { Button } from "../ui/Button";
import {
  Control,
  MarkControl,
  MotionControl,
  PracticeControl,
  SimulationCases,
  overlayButton,
  overlaySurface,
  tip,
} from "./Controls";
import { Practice } from "./Practice";
import { Scene } from "./Scene";
import { guardDoubleClick, guardRepeat, sessionPanel } from "./Shared";
import { useControlBar, useFullscreen, useMotion } from "./usePlayback";
import type { PlayerProps, Reason } from ".";

type Menu = "settings" | "simulate";

// The two strips share the same insets. At narrow widths the source line
// sits below the upper strip, leaving less space for menus and warnings.
const viewport = [
  "sp-live sp-play @container-size fixed inset-0 overflow-hidden bg-[#020509] text-sm leading-[1.45] text-foreground outline-none",
  "[--edge:clamp(8px,2.2vw,36px)] [--inset:clamp(6px,2vh,20px)] [--strip:calc(2*var(--inset)+44px)]",
].join(" ");
const controls = [
  "sp-controls pointer-events-none absolute inset-0 isolate [--details:0px] @max-[781px]:[--details:42px] [--control:44px] @max-[391px]:[--control:min(44px,13cqw)]",
  // Delaying visibility on reveal would prevent immediate keyboard focus.
  "motion-safe:transition-opacity inert:invisible inert:opacity-0 motion-safe:inert:transition-[opacity,visibility] motion-safe:inert:duration-180",
  "before:absolute before:inset-0 before:bg-linear-to-b before:from-[#01050c]/86 before:via-[#01050c]/65 before:via-[calc(var(--strip)+var(--details))] before:to-transparent before:to-[min(50%,165px)]",
  "after:absolute after:inset-0 after:-z-1 after:bg-linear-to-t after:from-[#01050c]/92 after:via-[#01050c]/60 after:via-(length:--strip) after:to-transparent after:to-[min(47%,155px)]",
].join(" ");
const contrast = "forced-colors:rounded-md forced-colors:bg-[Canvas] forced-colors:text-[CanvasText]";
const toolbar = `absolute inset-x-(--edge) flex h-(--control) items-center gap-1.5 text-white text-shadow-[0_1px_5px_#0009] @max-[631px]:gap-0 ${contrast}`;
const source = `mr-auto text-[13px] text-[#e4edf5] @max-[781px]:absolute @max-[781px]:top-full @max-[781px]:left-0 @max-[781px]:text-xs @max-[781px]:leading-[1.6] ${contrast}`;
const grant = "border-l border-white/40 pl-2";
const badge = [
  "pointer-events-none absolute top-[calc(var(--inset)+22px)] left-(--edge) z-1 inline-flex -translate-y-1/2 items-center gap-2 rounded-full border border-white/27 bg-[#050d18]/78 px-2.5 py-1.5",
  "text-[11px] leading-[1.3] font-[680] tracking-[.08em] text-white uppercase @max-[391px]:gap-1.25 @max-[391px]:px-1.75 @max-[391px]:text-[10px] @max-[391px]:tracking-[.04em]",
  "before:size-1.75 before:rounded-full before:bg-[#68e6d3] forced-colors:before:bg-[Highlight]",
  overlaySurface,
].join(" ");
const popup = "pointer-events-auto max-h-[calc(100%-2*var(--strip)-var(--details))]";
const belowHeader = `${popup} top-[calc(var(--strip)+var(--details))]`;
const overlayTheme = {
  variant: "overlay",
  triggerClassName: overlayButton,
  menuClassName: `${belowHeader} right-(--edge) bottom-auto left-auto m-0 text-shadow-none`,
} as const;
const menuPanel = [
  popup,
  sessionPanel,
  overlaySurface,
  "absolute right-(--edge) bottom-(--strip) z-2 w-[min(400px,100%-2*var(--edge))] overflow-auto scroll-pt-13 scroll-pb-3 rounded-2xl border border-line bg-panel px-4.5 pb-4.5 shadow-[0_16px_70px_#0008] focus:outline-none",
].join(" ");
const warningsPanel = [
  belowHeader,
  "absolute left-(--edge) grid max-w-[min(390px,100%-2*var(--edge))] gap-2 overflow-auto text-[13px] leading-[1.4]",
  "*:rounded-[10px] *:bg-[#050d18]/90 *:p-2.5 *:text-white forced-colors:*:border forced-colors:*:border-[CanvasText] forced-colors:*:bg-[Canvas] forced-colors:*:text-[CanvasText]",
].join(" ");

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
      className={viewport}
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
        className={`sp-screen @container-size absolute inset-0 grid place-items-center outline-none ${!visible && !practice ? "cursor-none" : ""}`}
      >
        <Scene paused={motion.paused} onSample={motion.sample} />
        {practice && <Practice stop={stopPractice} exit={exitPractice} />}
      </div>
      <span className={badge}>Simulated play</span>
      {!visible && (
        <Button
          className="sr-only focus:not-sr-only focus:absolute! focus:bottom-4 focus:left-1/2 focus:-translate-x-1/2"
          onClick={() => focusOnReveal(practiceButton.current ?? simulateButton.current)}
        >
          Show controls
        </Button>
      )}
      <div ref={bar} inert={!visible} className={controls} onFocus={reveal} onBlur={reveal}>
        <div className={`${toolbar} top-(--inset) justify-end @[781px]:pl-[154px]`}>
          <div className={source}>
            <div className="flex items-center gap-2">
              <h1
                id="sp-title"
                className="text-lg leading-tight font-[680] tracking-tight text-white @max-[781px]:text-sm"
              >
                {pcName}
              </h1>
              <span className={grant}>{inputAllowed ? "Input approved" : "Input off at host"}</span>
              <span className={grant}>{audioAllowed ? "Audio approved" : audioStatus}</span>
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
            variant="below"
            label="Simulate"
            ref={simulateButton}
            aria-expanded={menu === "simulate"}
            aria-controls={menu === "simulate" ? "sp-simulations" : undefined}
            onClick={() => toggleMenu("simulate")}
          />
          <ThemePicker disabled={false} {...overlayTheme} />
          <Control
            icon="stopSharing"
            variant="end"
            label="Simulate host stop"
            caption
            onClick={() => stop("Host stopped sharing")}
          />
        </div>

        <div className={`${toolbar} bottom-(--inset)`}>
          <MotionControl {...motion} />
          {audioAllowed && (
            <>
              <LocalVolume prefs={prefs} compact />
              <p
                role="status"
                className="pl-2 text-[13px] text-[#e4edf5] @max-[1200px]:text-xs @max-[1001px]:sr-only"
              >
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
            variant="disconnect"
            aria-describedby="sp-stop-note"
            onClick={() => stop("Disconnected")}
          />
          <span
            id="sp-stop-note"
            className={`${tip} right-0 bottom-[calc(100%+6px)] hidden w-full max-w-[230px] text-balance peer-hover:block peer-focus-visible:block`}
          >
            Disconnect ends sharing. Your game stays open.
          </span>
        </div>

        {menu && (
          <div
            key={menu}
            ref={panel}
            role="region"
            aria-labelledby="sp-menu-title"
            tabIndex={-1}
            className={menuPanel}
          >
            <div className="sticky top-0 mb-2 flex items-center justify-between bg-panel">
              <h2 id="sp-menu-title" className="m-0 text-lg font-semibold">
                {menu === "settings" ? "Session settings" : "Simulate an interruption"}
              </h2>
              <Button
                variant="quiet"
                className="grid size-11 shrink-0 place-items-center rounded-full focus-visible:outline-offset-0!"
                aria-label="Close menu"
                onClick={closeMenu}
              >
                <Icon name="close" />
              </Button>
            </div>
            {menu === "settings" ? (
              <div id="sp-settings" className="grid gap-3">
                <p className="text-muted">Offline preview · No capture or remote control</p>
                {audioAllowed && (
                  <div className="@[631px]:hidden">
                    <strong className="text-[15px] font-[630]">Playback volume</strong>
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
        <div className={warningsPanel}>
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
