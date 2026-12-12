import { useEffect, useLayoutEffect, useRef, useState, type ComponentProps, type Ref } from "react";
import { Icon } from "../Icon";
import { LastSession, type Diagnostics } from "../insights";
import type { PlaybackOptions } from "../preferences";
import { Playback } from "./Playback";
import { guardDoubleClick, guardRepeat, TestStages } from "./Shared";
import "./player.css";

export type PlayerProps = {
  kind: "test" | "play";
  prefs: ComponentProps<typeof PlaybackOptions>["prefs"];
  insights: ComponentProps<typeof Diagnostics>["insights"];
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

const testResults = {
  "Test complete": "The local preview finished. A LAN test needs both PCs. Start play separately and approve sharing on the gaming PC.",
  "Host unavailable": "Wake the gaming PC and check that both devices are on the same local network.",
  "Software fallback": "Hardware encoding was unavailable in this example. Check encoder support on the gaming PC before testing again.",
  "Presentation stalled": "The simulated picture stopped updating. Check the laptop display and graphics driver, then repeat the test.",
};

const interruptions = {
  "Connection timed out": "The PC didn’t respond in time. Check that it’s awake and running Stream I/O.",
  "Connection lost": "The cause is unknown. Check both PCs and their network connection.",
  "Host stopped sharing": "The game stays open. Ask the host before starting another session.",
  "Access revoked": "The gaming PC removed this laptop. Pair again on both devices to resume sharing.",
  "Display unavailable": "The selected display disappeared. Choose a display on the gaming PC and approve a new session.",
  "Cleanup unconfirmed": "Could not confirm the previous session closed. Retry cleanup once or exit this simulation. Exiting won’t confirm closure.",
};

export type Reason = keyof typeof testResults | keyof typeof interruptions | "Disconnected" | "Test cancelled";
type State =
  | { phase: "running" }
  | { phase: "closing" | "ended" | "summary" | "retrying" | "cancelled" | "ready"; reason: Reason };

export function Player(props: PlayerProps) {
  const { kind, insights, onExit, onRetry } = props;
  // Revocation forgets the bookmark immediately. Keep the affected device
  // name until its outcome is dismissed.
  const [pcName] = useState(props.pcName ?? "Gaming PC");
  const [state, setState] = useState<State>({ phase: "running" });
  const heading = useRef<HTMLHeadingElement>(null);
  const primary = useRef<HTMLButtonElement>(null);
  const started = useRef(false);
  const eligible = state.phase !== "running" &&
    (state.reason === "Connection lost" || state.reason === "Connection timed out");

  useLayoutEffect(() => {
    if (!started.current) {
      started.current = true;
      insights.start(kind);
    }
  }, [insights.start, kind]);

  // Each transition owns exactly one deadline. Reject expired callbacks if a
  // click, cleanup or cancellation has already consumed this state object.
  useEffect(() => {
    const advance = (next: State) => setState(current => current === state ? next : current);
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
      insights.end(state.reason);
      if (state.reason === "Disconnected" || state.reason === "Test cancelled") {
        onExit();
        return;
      }
      // The completed summary will take focus on the next render.
      if (eligible) return;
    }
    (primary.current ?? heading.current)?.focus();
  }, [state, insights.end, onExit, onRetry, eligible]);

  if (state.phase === "running") {
    return <Playback {...props} stop={reason => {
      if (reason === "Access revoked") props.onAccessRevoked?.();
      if (reason === "Display unavailable") props.onDisplayLost?.();
      setState(current => current === state ? { phase: "closing", reason } : current);
    }} />;
  }

  const { phase, reason } = state;
  const closing = phase === "closing";
  const checkPC = () => setState({ phase: "retrying", reason });
  if (phase === "summary") {
    return <LastSession insights={insights} onBack={onExit} onCheck={eligible ? checkPC : undefined} />;
  }
  const summary = kind === "play" && phase === "ended" && insights.hasSummary &&
    <button type="button" className="action secondary" aria-describedby="sp-outcome-title sp-description"
      autoFocus={eligible} onClick={() => setState({ phase: "summary", reason })}>Last session</button>;
  const messages: Partial<Record<Reason, string>> = { ...testResults, ...interruptions };
  let title: string = reason;
  let description = messages[reason];
  if (closing) {
    title = reason === "Disconnected" ? "Disconnecting…" : reason === "Test cancelled" ?
      "Cancelling test…" : "Closing session…";
    description = "Clearing the local preview. The game stays open.";
  } else if (phase === "retrying") {
    title = "Checking PC…";
    description = "Checking the saved pairing. Connect again and request fresh approval on the gaming PC.";
  } else if (phase === "cancelled") {
    title = "Retry cancelled";
    description = "No retries left. Return home to start again.";
  }

  return (
    <section className="sp sp-outcome" aria-labelledby="sp-outcome-title"
      onKeyDown={guardRepeat} onClickCapture={guardDoubleClick}>
      <div>
        <p className="sp-kicker"><Icon name={closing || phase === "retrying" ? "clock" : "info"} /> Simulation · {pcName}</p>
        <h1 id="sp-outcome-title" ref={heading} tabIndex={-1}>{title}</h1>
        <p id="sp-description">{description}</p>
        {eligible && phase === "ended" &&
          <p>Check your saved PC once, then connect again for fresh approval. Checking won’t start sharing.</p>}
        <div className="sp-outcome-actions">
          {eligible && summary}
          <Actions {...props} state={state} advance={setState} primary={primary} />
          {!eligible && summary}
        </div>
      </div>
      {kind === "test" && !closing && <TestStages reason={reason} />}
    </section>
  );
}

function Actions({ state, advance, primary, kind, onExit, onRevoke, onReturnToHost, onAbandon, insights }: PlayerProps & {
  state: Exclude<State, { phase: "running" }>;
  advance: (next: State) => void;
  primary: Ref<HTMLButtonElement>;
}) {
  const { phase, reason } = state;
  const focus = { ref: primary, "aria-describedby": "sp-outcome-title sp-description" };
  if (phase === "retrying") {
    return <button type="button" className="action secondary" {...focus}
      onClick={() => advance({ phase: "cancelled", reason })}>Cancel retry</button>;
  }
  if (phase === "ended") {
    switch (reason) {
      case "Cleanup unconfirmed":
        return <>
          <button type="button" className="action" {...focus}
            onClick={() => advance({ phase: "closing", reason: "Connection lost" })}>Retry cleanup</button>
          {onAbandon && <button type="button" className="action secondary" onClick={() => {
            insights.end(reason);
            onAbandon();
          }}>Exit simulation</button>}
        </>;
      case "Connection lost":
      case "Connection timed out":
        return <>
          <button type="button" className="action" {...focus}
            onClick={() => advance({ phase: "retrying", reason })}><Icon name="retry" />Check PC</button>
          <button type="button" className="action secondary" onClick={onExit}>Back to home</button>
        </>;
      case "Access revoked":
        return <button type="button" className="action" {...focus} onClick={onRevoke}>Return to pairing</button>;
      case "Display unavailable":
        return <button type="button" className="action" {...focus} onClick={onReturnToHost}>Return to gaming PC</button>;
    }
  }
  if (phase === "cancelled" || phase === "ended") {
    return <button type="button" className="action" {...focus} onClick={onExit}>
      {kind === "play" ? "Back to home" : "Back to PC picker"}
    </button>;
  }
  return null;
}
