import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Icon } from "../Icon";
import { Diagnostics } from "../insights";
import { PlaybackOptions } from "../preferences";
import { Practice } from "./Practice";
import { Scene } from "./Scene";
import type { PlayerProps, Reason } from ".";
import { guardDoubleClick, guardRepeat, TestStages } from "./Shared";

const testCases = [
  ["Missing host", "Host unavailable"],
  ["Software fallback", "Software fallback"],
  ["Stalled presentation", "Presentation stalled"],
] as const;
const playCases = [
  ["Timeout", "Connection timed out"],
  ["Lost connection", "Connection lost"],
  ["Display loss", "Display unavailable"],
  ["Revoke access", "Access revoked"],
  ["Unconfirmed cleanup", "Cleanup unconfirmed"],
] as const;

export function Playback({ kind, prefs, insights, pcName = "Gaming PC", audioAllowed, inputAllowed, stop }:
  PlayerProps & { stop: (reason: Reason) => void }) {
  const test = kind === "test";
  const player = useRef<HTMLElement>(null);
  const title = useRef<HTMLHeadingElement>(null);
  const fullscreenButton = useRef<HTMLButtonElement>(null);
  const practiceButton = useRef<HTMLButtonElement>(null);
  const simulateButton = useRef<HTMLButtonElement>(null);
  const diagnosticsButton = useRef<HTMLButtonElement>(null);
  const bar = useRef<HTMLDivElement>(null);
  const [fullscreen, setFullscreen] = useState(false);
  const [denied, setDenied] = useState(false);
  const [simulate, setSimulate] = useState(false);
  const [diagnostics, setDiagnostics] = useState(false);
  const [settings, setSettings] = useState(false);
  const [practice, setPractice] = useState(false);
  const approved = !test && inputAllowed;
  const available = approved && !simulate && !settings && !diagnostics;
  const practicing = available && practice;
  const stopPractice = useCallback(() => setPractice(false), []);
  useLayoutEffect(() => {
    if (!available) stopPractice();
  }, [available, stopPractice]);
  function exitPractice() {
    stopPractice();
    practiceButton.current?.focus();
  }

  const [paused, setPaused] = useState(() => matchMedia("(prefers-reduced-motion: reduce)").matches);
  const [rate, setRate] = useState<number>();
  const [visible, setVisible] = useState(true);
  const idle = useRef<number>(undefined);
  const { record } = insights;
  const sample = useCallback((updates: number, elapsedMs: number, interval: number) => {
    record({ elapsedMs, presented: updates });
    setRate(interval > 0 ? Math.round(updates * 1000 / interval) : undefined);
  }, [record]);

  useLayoutEffect(() => {
    title.current?.focus();
    const motion = matchMedia("(prefers-reduced-motion: reduce)");
    const reduce = () => { if (motion.matches) setPaused(true); };
    motion.addEventListener("change", reduce);
    return () => motion.removeEventListener("change", reduce);
  }, []);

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

  const reveal = useCallback(() => {
    window.clearTimeout(idle.current);
    setVisible(true);
    if (test || simulate || diagnostics || settings || practicing) return;
    idle.current = window.setTimeout(() => {
      if (!bar.current?.contains(document.activeElement)) setVisible(false);
    }, 5000);
  }, [test, simulate, diagnostics, settings, practicing]);

  useEffect(() => {
    reveal();
    if (simulate || settings) bar.current?.scrollIntoView({ block: "nearest" });
    return () => window.clearTimeout(idle.current);
  }, [reveal, simulate, settings]);

  const audio = !test && audioAllowed;
  return (
    <section className={test ? "sp sp-live" : "sp sp-live sp-play"} ref={player} aria-labelledby="sp-title"
      data-practice-allowed={approved || undefined}
      onPointerMove={event => {
        if (!(event.target as Element).closest(".sp-show")) reveal();
      }}
      onClickCapture={guardDoubleClick}
      onKeyDown={event => {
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
          setVisible(false);
        } else if (event.key === "Tab") reveal();
      }}>
      <div className="sp-top">
        <h1 id="sp-title" tabIndex={-1} ref={title}>{test ? "Test your setup" : pcName}</h1>
        {test ?
          <button type="button" className="action" onClick={() => stop("Test cancelled")}>
            <Icon name="close" />Cancel test
          </button> :
          <>
            {approved && <div className="sp-practice-controls">
              <button type="button" ref={practiceButton} disabled={!available}
                className={practicing ? "action" : "action secondary"}
                aria-describedby="sp-instructions"
                onMouseDown={event => { if (practicing) event.preventDefault(); }}
                onClick={() => practicing ? exitPractice() : setPractice(true)}>
                {practicing ? "Stop practice" : "Start practice"}
              </button>
              <div id="sp-instructions">
                <strong>Local practice {practicing ? "on" : "off"}</strong>
                <p>Click or use arrows · Esc to stop</p>
              </div>
            </div>}
            <button type="button" className="action secondary" onClick={() => stop("Host stopped sharing")}>
              <Icon name="monitor" />Stop sharing</button>
            <button type="button" className="action secondary" ref={fullscreenButton} onClick={toggleFullscreen}>
              <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
                <path d={fullscreen ? "M3 9h6V3m6 0v6h6M3 15h6v6m6 0v-6h6" : "M3 9V3h6m6 0h6v6M3 15v6h6m6 0h6v-6"} />
              </svg>
              {fullscreen ? "Exit fullscreen" : "Fullscreen"}
            </button>
          </>}
      </div>
      {denied && <p role="status">Fullscreen unavailable. Check your window permissions or press Escape to exit.</p>}
      <div className={test ? "sp-view sp-test" : "sp-view"}>
        <div className="sp-screen">
          <Scene paused={paused} onSample={sample} />
          {!visible && <button type="button" className="action secondary sp-show" onClick={() => {
            reveal();
            fullscreenButton.current?.focus();
          }}>Show controls</button>}
          {practicing ? <Practice stop={stopPractice} exit={exitPractice} /> :
            <span className="sp-tag">{test ? "Local test scene" : "Simulated play"}</span>}
        </div>
        {test && <TestStages />}
      </div>
      <div className="sp-bar" ref={bar} onBlur={reveal} style={{ visibility: visible ? "visible" : "hidden" }}>
        <div className="sp-row">
          <div className="sp-readout">
            {test ? <>
              <strong>15-second preview · {pcName}</strong>
              <p>Generated here. LAN, capture, audio and input are off.</p>
            </> : <>
              <strong>{inputAllowed ? "Input approved (simulated)" : "Input off at host"}</strong>
              <p>{prefs.quality} requested · No live profile</p>
              <p id="sp-stop-note">Disconnect ends sharing. Your game stays open.</p>
            </>}
          </div>
          <div className="sp-cadence">
            <button type="button" className="action secondary" aria-label={paused ? "Resume motion" : "Pause motion"}
              onClick={() => { setPaused(!paused); setRate(undefined); }}><Icon name={paused ? "play" : "pause"} /></button>
            <span>Local motion<br />{paused ? "Paused" : rate == null ? "Measuring…" : rate + " updates/s"}</span>
          </div>
          <button type="button" className="action secondary" ref={diagnosticsButton}
            aria-haspopup="dialog" onClick={() => setDiagnostics(true)}>
            <Icon name="info" />Diagnostics
          </button>
          <button type="button" className="action secondary" ref={simulateButton} aria-expanded={simulate}
            aria-controls="sp-simulations" onClick={() => setSimulate(!simulate)}>Simulate<Icon name="down" /></button>
          {!test && <button type="button" className="action" aria-describedby="sp-stop-note"
            onClick={() => stop("Disconnected")}><Icon name="close" />Disconnect</button>}
        </div>
        <div id="sp-simulations" className="sp-cases" hidden={!simulate}>
          {(test ? testCases : playCases).map(([label, reason]) =>
            <button type="button" key={label} className="action secondary" onClick={() => stop(reason)}>{label}</button>)}
        </div>
        <PlaybackOptions prefs={prefs} audioAllowed={audio} onOpenChange={setSettings} />
      </div>
      {diagnostics && <Diagnostics insights={insights} onClose={() => {
        setDiagnostics(false);
        diagnosticsButton.current?.focus();
      }} />}
    </section>
  );
}
