import { useLayoutEffect, useRef, useState } from "react";
import { Icon } from "../Icon";
import { Diagnostics, useDiagnostics } from "../insights";
import { usePlaybackOptions } from "../preferences/Playback";
import { Actions } from "../ui/Actions";
import { Button } from "../ui/Button";
import { MotionControl, SimulationCases } from "./Controls";
import { Scene } from "./Scene";
import { guardDoubleClick, guardRepeat, TestStages } from "./Shared";
import { useMotion } from "./usePlayback";
import type { PlayerProps, Reason } from ".";

// Keep the timed preview and its equal LAN checklist outside immersive play.
export function TestPreview({
  pcName = "Gaming PC",
  prefs,
  insights,
  stop,
}: PlayerProps & { stop: (reason: Reason) => void }) {
  const title = useRef<HTMLHeadingElement>(null);
  const simulateButton = useRef<HTMLButtonElement>(null);
  const diagnosticsButton = useRef<HTMLButtonElement>(null);
  const bar = useRef<HTMLDivElement>(null);
  const [simulate, setSimulate] = useState(false);
  const [open, setOpen] = useState(false);
  const { audioStatus, settings, warnings } = usePlaybackOptions(prefs, false);
  const readings = useDiagnostics(insights.inspect);
  const motion = useMotion(insights.record);

  useLayoutEffect(() => {
    title.current?.focus();
  }, []);
  useLayoutEffect(() => {
    if (open || simulate) bar.current?.scrollIntoView({ block: "nearest" });
  }, [open, simulate]);

  return (
    <section
      className="sp sp-live"
      aria-labelledby="sp-title"
      onClickCapture={guardDoubleClick}
      onKeyDown={(event) => {
        guardRepeat(event);
        if (!readings.live && event.key === "Escape" && simulate) {
          event.preventDefault();
          setSimulate(false);
          simulateButton.current?.focus();
        }
      }}
    >
      <Actions className="sp-top mb-3.5">
        <h1 id="sp-title" tabIndex={-1} ref={title}>
          Test your setup
        </h1>
        <Button onClick={() => stop("Test cancelled")} leading={<Icon name="close" />}>
          Cancel test
        </Button>
      </Actions>
      <div className="sp-view grid sp-test grid-cols-(--panel-pair)">
        <div className="sp-screen relative grid min-w-0 place-items-center">
          <Scene paused={motion.paused} onSample={motion.sample} />
          <span className="sp-tag">Local test scene</span>
        </div>
        <TestStages />
      </div>
      <div className="sp-bar grid gap-2" ref={bar}>
        <Actions className="sp-row">
          <div className="sp-readout mr-auto">
            <strong>15-second preview · {pcName}</strong>
            <p>Generated here. LAN, capture, audio and input are off.</p>
          </div>
          <MotionControl {...motion} />
          <Button
            variant="secondary"
            ref={diagnosticsButton}
            aria-haspopup="dialog"
            onClick={readings.open}
            leading={<Icon name="info" />}
          >
            Diagnostics
          </Button>
          <Button
            variant="secondary"
            ref={simulateButton}
            aria-expanded={simulate}
            aria-controls="sp-simulations"
            onClick={() => setSimulate(!simulate)}
            trailing={<Icon name="down" />}
          >
            Simulate
          </Button>
        </Actions>
        <SimulationCases test open={simulate} stop={stop} />
        <div className="pref-session w-full">
          <div className="pref-audio-bar flex flex-wrap items-center gap-3">
            <p role="status">{audioStatus}</p>
            <Button
              variant="secondary"
              className="ml-auto"
              aria-expanded={open}
              trailing={<Icon name="down" />}
              onClick={() => setOpen(!open)}
            >
              Session settings
            </Button>
          </div>
          {warnings}
          {open && <div className="pt-4">{settings}</div>}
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
