import { Actions } from "../ui/Actions";
import { Button } from "../ui/Button";
import { Panel } from "../ui/Panel";
import { RecoveryActions, outcomeCopy, type Reason } from "./Recovery";
export type { Reason } from "./Recovery";
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Icon } from "../Icon";
import { LastSession, type Insights } from "../insights";
import type { Preferences } from "../preferences";
import { Playback } from "./Playback";
import { TestPreview } from "./TestPreview";
import { guardDoubleClick, guardRepeat, TestStages } from "./Shared";
import "./player.css";

export type PlayerProps = {
  kind: "test" | "play";
  prefs: Preferences;
  header?: ReactNode;
  notices?: ReactNode;
  insights: Insights;
  audioAllowed: boolean;
  inputAllowed: boolean;
  pcName?: string;
  onExit: () => void;
  onRetry: () => void;
  onRevoke: () => void;
  onAccessRevoked?: () => void;
  onDisplayLost?: () => void;
  onReturnToHost: () => void;
  onAbandon?: () => void;
};

export type State =
  | { phase: "running" }
  | { phase: "closing" | "ended" | "summary" | "retrying" | "cancelled" | "ready"; reason: Reason };

export function Player(props: PlayerProps) {
  const { kind, insights, onExit, onRetry } = props;
  const { start, end } = insights;
  // Revocation forgets the bookmark immediately. Keep the affected device
  // name until its outcome is dismissed.
  const [pcName] = useState(props.pcName ?? "Gaming PC");
  const [state, setState] = useState<State>({ phase: "running" });
  const heading = useRef<HTMLHeadingElement>(null);
  const primary = useRef<HTMLButtonElement>(null);
  const started = useRef(false);
  const eligible =
    state.phase !== "running" &&
    (state.reason === "Connection lost" || state.reason === "Connection timed out");

  useLayoutEffect(() => {
    if (!started.current) {
      started.current = true;
      start(kind);
    }
  }, [start, kind]);

  // Each transition owns exactly one deadline. Reject expired callbacks if a
  // click, cleanup or cancellation has already consumed this state object.
  useEffect(() => {
    const advance = (next: State) => setState((current) => (current === state ? next : current));
    let timer: number;
    if (state.phase === "running" && kind === "test") {
      timer = window.setTimeout(() => advance({ phase: "closing", reason: "Test complete" }), 15_000);
    } else if (state.phase === "closing") {
      timer = window.setTimeout(() => advance({ phase: "ended", reason: state.reason }), 650);
    } else if (state.phase === "retrying") {
      timer = window.setTimeout(() => advance({ phase: "ready", reason: state.reason }), 1500);
    }
    return () => window.clearTimeout(timer);
  }, [state, kind]);

  const previous = useRef<State>(state);
  useLayoutEffect(() => {
    if (previous.current === state) return;
    previous.current = state;
    if (state.phase === "ready") {
      onRetry();
      return;
    }
    if (state.phase === "ended" && state.reason !== "Cleanup unconfirmed") {
      end(state.reason);
      if (state.reason === "Disconnected" || state.reason === "Test cancelled") {
        onExit();
        return;
      }
      // The completed summary will take focus on the next render.
      if (eligible) return;
    }
    (primary.current ?? heading.current)?.focus();
  }, [state, end, onExit, onRetry, eligible]);

  if (state.phase === "running") {
    const View = kind === "test" ? TestPreview : Playback;
    return (
      <View
        {...props}
        stop={(reason) => {
          if (reason === "Access revoked") props.onAccessRevoked?.();
          if (reason === "Display unavailable") props.onDisplayLost?.();
          setState((current) => (current === state ? { phase: "closing", reason } : current));
        }}
      />
    );
  }

  const { phase, reason } = state;
  const closing = phase === "closing";
  const checkPC = () => setState({ phase: "retrying", reason });
  if (phase === "summary") {
    return (
      <>
        {props.header}
        <LastSession insights={insights} onBack={onExit} onCheck={eligible ? checkPC : undefined} />
      </>
    );
  }
  const summary = kind === "play" && phase === "ended" && insights.hasSummary && (
    <Button
      variant="secondary"
      aria-describedby="sp-outcome-title sp-description"
      autoFocus={eligible}
      onClick={() => setState({ phase: "summary", reason })}
    >
      Last session
    </Button>
  );
  const { title, description } = outcomeCopy(state);
  const showStages = kind === "test" && !closing;
  return (
    <>
      {props.header}
      <Panel
        className="sp sp-outcome grid grid-cols-(--panel-pair) gap-6 overflow-hidden"
        aria-labelledby="sp-outcome-title"
        onKeyDown={guardRepeat}
        onClickCapture={guardDoubleClick}
      >
        <div className={showStages ? "grid content-center" : "col-span-full grid content-center"}>
          <p className="sp-kicker flex flex-wrap items-center gap-2.5">
            <Icon name={closing || phase === "retrying" ? "clock" : "info"} /> Simulation · {pcName}
          </p>
          <h1 id="sp-outcome-title" ref={heading} tabIndex={-1}>
            {title}
          </h1>
          <p id="sp-description">{description}</p>
          {eligible && phase === "ended" && (
            <p>
              Check your saved PC once, then connect again for fresh approval. Checking won’t start sharing.
            </p>
          )}
          <Actions className="sp-outcome-actions mt-6">
            {eligible && summary}
            <RecoveryActions {...props} state={state} advance={setState} primary={primary} />
            {!eligible && summary}
          </Actions>
        </div>
        {showStages && <TestStages reason={reason} />}
      </Panel>
    </>
  );
}
