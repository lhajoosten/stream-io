import { useLayoutEffect, useRef, useState } from "react";
import { Icon } from "../Icon";
import { Diagnostics, useDiagnostics } from "../insights";
import { usePlaybackOptions } from "../preferences/Playback";
import { Actions } from "../ui/Actions";
import { MotionControl, SimulationCases } from "./Controls";
import { Scene } from "./Scene";
import {
  guardDoubleClick,
  guardRepeat,
  PlayerAction,
  playerColumns,
  playerFrame,
  sessionPanel,
  TestStages,
} from "./Shared";
import { useMotion } from "./usePlayback";
import type { PlayerProps, Reason } from ".";

const previewAction = "bg-surface! max-[561px]:gap-1.25 max-[561px]:px-2";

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
      className={`sp-live ${playerFrame}`}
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
      <Actions className="mb-3.5">
        <h1
          className="mr-auto text-[clamp(1.55rem,3vw,2rem)] leading-[1.16] font-[680] tracking-[-.045em] focus:outline-none"
          id="sp-title"
          tabIndex={-1}
          ref={title}
        >
          Test your setup
        </h1>
        <PlayerAction onClick={() => stop("Test cancelled")} leading={<Icon name="close" />}>
          Cancel test
        </PlayerAction>
      </Actions>
      <div
        className={`sp-test ${playerColumns} overflow-hidden rounded-t-2xl border border-b-0 border-line bg-panel shadow-panel forced-colors:border-b forced-colors:border-[CanvasText]`}
      >
        <div className="sp-screen @container-size relative grid min-h-[clamp(200px,100dvh-338px,680px)] min-w-0 place-items-center bg-[#020509] max-[901px]:aspect-video max-[901px]:min-h-0 max-[901px]:w-full">
          <Scene paused={motion.paused} onSample={motion.sample} />
          <span className="absolute top-3 left-3 rounded-md bg-panel px-2.5 py-1.5 text-[.7rem] font-[680] tracking-[.11em] text-foreground uppercase max-[561px]:top-1.5 max-[561px]:left-1.5 forced-colors:border forced-colors:border-[CanvasText]">
            Local test scene
          </span>
        </div>
        <TestStages />
      </div>
      <div
        className="grid gap-2 rounded-b-2xl border border-line bg-panel px-[clamp(12px,1.6vw,22px)] py-3 shadow-panel forced-colors:border-[CanvasText]"
        ref={bar}
      >
        <Actions className="max-[561px]:grid max-[561px]:grid-cols-2">
          <div className="col-span-full mr-auto">
            <strong>15-second preview · {pcName}</strong>
            <p className="text-[.8125rem] text-muted">
              Generated here. LAN, capture, audio and input are off.
            </p>
          </div>
          <MotionControl {...motion} preview />
          <PlayerAction
            variant="secondary"
            className={previewAction}
            ref={diagnosticsButton}
            aria-haspopup="dialog"
            onClick={readings.open}
            leading={<Icon name="info" />}
          >
            Diagnostics
          </PlayerAction>
          <PlayerAction
            variant="secondary"
            className={previewAction}
            ref={simulateButton}
            aria-expanded={simulate}
            aria-controls="sp-simulations"
            onClick={() => setSimulate(!simulate)}
            trailing={<Icon name="down" />}
          >
            Simulate
          </PlayerAction>
        </Actions>
        <SimulationCases test open={simulate} stop={stop} />
        <div className={`${sessionPanel} w-full`}>
          <div className="flex flex-wrap items-center gap-3 max-[521px]:gap-2">
            <p role="status" className="text-[13px] text-muted">
              {audioStatus}
            </p>
            <PlayerAction
              variant="secondary"
              className="ml-auto px-3! py-2! max-[521px]:w-full"
              aria-expanded={open}
              trailing={<Icon name="down" />}
              onClick={() => setOpen(!open)}
            >
              Session settings
            </PlayerAction>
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
