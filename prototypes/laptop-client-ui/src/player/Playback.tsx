import { Button } from "../ui/Button";
import { Actions } from "../ui/Actions";
import { useControlBar, useFullscreen, useMotion } from "./usePlayback";
import { MarkControl, SimulationCases, PlaybackStatus, PracticeControl } from "./Controls";
import { useCallback, useLayoutEffect, useRef, useState } from "react";
import { Icon } from "../Icon";
import { Diagnostics, useDiagnostics } from "../insights";
import { PlaybackOptions } from "../preferences";
import { Practice } from "./Practice";
import { Scene } from "./Scene";
import type { PlayerProps, Reason } from ".";
import { guardDoubleClick, guardRepeat, TestStages } from "./Shared";

export function Playback({
  kind,
  prefs,
  insights,
  pcName = "Gaming PC",
  audioAllowed,
  inputAllowed,
  stop,
}: PlayerProps & { stop: (reason: Reason) => void }) {
  const test = kind === "test";
  const { player, fullscreenButton, fullscreen, denied, toggleFullscreen } = useFullscreen();
  const title = useRef<HTMLHeadingElement>(null);
  const practiceButton = useRef<HTMLButtonElement>(null);
  const simulateButton = useRef<HTMLButtonElement>(null);
  const diagnosticsButton = useRef<HTMLButtonElement>(null);
  const [simulate, setSimulate] = useState(false);
  const readings = useDiagnostics(insights.inspect);
  const diagnostics = !!readings.live;
  const [settings, setSettings] = useState(false);
  const [practice, setPractice] = useState(false);
  const approved = !test && inputAllowed;
  const available = approved && !simulate && !settings && !diagnostics;
  const practicing = available && practice;
  const stopPractice = useCallback(() => setPractice(false), []);
  useLayoutEffect(() => {
    title.current?.focus();
  }, []);
  function exitPractice() {
    stopPractice();
    practiceButton.current?.focus();
  }

  const { paused, rate, toggleMotion, sample } = useMotion(insights.record);
  const { visible, bar, reveal, hide } = useControlBar(
    test || simulate || diagnostics || settings || practicing,
    simulate || settings,
  );
  const audio = !test && audioAllowed;
  return (
    <section
      className={test ? "sp sp-live" : "sp sp-live sp-play"}
      ref={player}
      aria-labelledby="sp-title"
      data-practice-allowed={approved || undefined}
      onPointerMove={(event) => {
        if (event.target instanceof Element && !event.target.closest(".sp-show")) reveal();
      }}
      onClickCapture={guardDoubleClick}
      onKeyDown={(event) => {
        guardRepeat(event);
        if (diagnostics) return;
        if (event.key === "Escape" && simulate) {
          event.preventDefault();
          setSimulate(false);
          simulateButton.current?.focus();
        } else if (event.key === "Escape" && fullscreen) {
          event.preventDefault();
          void toggleFullscreen();
        } else if (event.key === "Escape" && !test && !settings) {
          title.current?.focus();
          hide();
        } else if (event.key === "Tab") reveal();
      }}
    >
      <Actions className="sp-top mb-3.5">
        <h1 id="sp-title" tabIndex={-1} ref={title}>
          {test ? "Test your setup" : pcName}
        </h1>
        {test ? (
          <Button onClick={() => stop("Test cancelled")} leading={<Icon name="close" />}>
            Cancel test
          </Button>
        ) : (
          <>
            {approved && (
              <PracticeControl
                ref={practiceButton}
                available={available}
                practicing={practicing}
                onToggle={() => {
                  if (practicing) return exitPractice();
                  reveal();
                  setPractice(true);
                }}
              />
            )}
            <MarkControl elapsedMs={readings.mark?.elapsedMs} onMark={readings.markNow} />
            <Button
              variant="secondary"
              onClick={() => stop("Host stopped sharing")}
              leading={<Icon name="monitor" />}
            >
              Stop sharing
            </Button>
            <Button
              variant="secondary"
              ref={fullscreenButton}
              onClick={toggleFullscreen}
              leading={
                <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
                  <path
                    d={
                      fullscreen ? "M3 9h6V3m6 0v6h6M3 15h6v6m6 0v-6h6" : "M3 9V3h6m6 0h6v6M3 15v6h6m6 0h6v-6"
                    }
                  />
                </svg>
              }
            >
              {fullscreen ? "Exit fullscreen" : "Fullscreen"}
            </Button>
          </>
        )}
      </Actions>
      {denied && (
        <p role="status">Fullscreen unavailable. Check your window permissions or press Escape to exit.</p>
      )}
      <div className={test ? "sp-view grid sp-test grid-cols-(--panel-pair)" : "sp-view grid"}>
        <div className="sp-screen relative grid min-w-0 place-items-center">
          <Scene paused={paused} onSample={sample} />
          {!visible && (
            <Button
              variant="secondary"
              className="sp-show"
              onClick={() => {
                reveal();
                fullscreenButton.current?.focus();
              }}
            >
              Show controls
            </Button>
          )}
          {practicing ? (
            <Practice stop={stopPractice} exit={exitPractice} />
          ) : (
            <span className="sp-tag">{test ? "Local test scene" : "Simulated play"}</span>
          )}
        </div>
        {test && <TestStages />}
      </div>
      <div
        className="sp-bar grid gap-2"
        ref={bar}
        onBlur={reveal}
        style={{ visibility: visible ? "visible" : "hidden" }}
      >
        <Actions className="sp-row">
          <PlaybackStatus test={test} pcName={pcName} inputAllowed={inputAllowed} quality={prefs.quality} />
          <div className="sp-cadence flex flex-wrap items-center gap-2.5 tabular-nums">
            <Button
              variant="secondary"
              aria-label={paused ? "Resume motion" : "Pause motion"}
              onClick={toggleMotion}
            >
              <Icon name={paused ? "play" : "pause"} />
            </Button>
            <span>
              Local motion
              <br />
              {paused ? "Paused" : rate == null ? "Measuring…" : rate + " updates/s"}
            </span>
          </div>
          <Button
            variant="secondary"
            ref={diagnosticsButton}
            aria-haspopup="dialog"
            onClick={() => {
              stopPractice();
              readings.open();
            }}
            leading={<Icon name="info" />}
          >
            Diagnostics
          </Button>
          <Button
            variant="secondary"
            ref={simulateButton}
            aria-expanded={simulate}
            aria-controls="sp-simulations"
            onClick={() => {
              stopPractice();
              setSimulate(!simulate);
            }}
            trailing={<Icon name="down" />}
          >
            Simulate
          </Button>
          {!test && (
            <Button
              aria-describedby="sp-stop-note"
              onClick={() => stop("Disconnected")}
              leading={<Icon name="close" />}
            >
              Disconnect
            </Button>
          )}
        </Actions>
        <SimulationCases test={test} open={simulate} stop={stop} />
        <PlaybackOptions
          prefs={prefs}
          audioAllowed={audio}
          onOpenChange={(open) => {
            stopPractice();
            setSettings(open);
          }}
        />
      </div>
      {diagnostics && (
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
