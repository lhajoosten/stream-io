import type { Ref } from "react";
import { Icon } from "../Icon";
import { PlayerAction } from "./Shared";
import type { PlayerProps, State } from ".";

const testResults = {
  "Test complete":
    "The local preview finished. A LAN test needs both PCs. Start play separately and approve sharing on the gaming PC.",
  "Host unavailable": "Wake the gaming PC and check that both devices are on the same local network.",
  "Software fallback":
    "Hardware encoding was unavailable in this example. Check encoder support on the gaming PC before testing again.",
  "Presentation stalled":
    "The simulated picture stopped updating. Check the laptop display and graphics driver, then repeat the test.",
};

const interruptions = {
  "Connection timed out": "The PC didn’t respond in time. Check that it’s awake and running Stream I/O.",
  "Connection lost": "The cause is unknown. Check both PCs and their network connection.",
  "Host stopped sharing": "The game stays open. Ask the host before starting another session.",
  "Access revoked": "The gaming PC removed this laptop. Pair again on both devices to resume sharing.",
  "Display unavailable":
    "The selected display disappeared. Choose a display on the gaming PC and approve a new session.",
  "Cleanup unconfirmed":
    "Could not confirm the previous session closed. Retry cleanup once or exit this simulation. Exiting won’t confirm closure.",
};

export type Reason =
  | keyof typeof testResults
  | keyof typeof interruptions
  | "Disconnected"
  | "Test cancelled";

type Outcome = Exclude<State, { phase: "running" }>;

export function outcomeCopy({ phase, reason }: Outcome) {
  const closing = phase === "closing";
  const messages: Partial<Record<Reason, string>> = { ...testResults, ...interruptions };
  let title: string = reason;
  let description = messages[reason];
  if (closing) {
    title =
      reason === "Disconnected"
        ? "Disconnecting…"
        : reason === "Test cancelled"
          ? "Cancelling test…"
          : "Closing session…";
    description = "Clearing the local preview. The game stays open.";
  } else if (phase === "retrying") {
    title = "Checking PC…";
    description = "Checking the saved pairing. Connect again and request fresh approval on the gaming PC.";
  } else if (phase === "cancelled") {
    title = "Retry cancelled";
    description = "No retries left. Return home to start again.";
  }

  return { title, description };
}

export function RecoveryActions({
  state,
  advance,
  primary,
  kind,
  onExit,
  onRevoke,
  onReturnToHost,
  onAbandon,
  insights,
}: PlayerProps & {
  state: Outcome;
  advance: (next: State) => void;
  primary: Ref<HTMLButtonElement>;
}) {
  const { phase, reason } = state;
  const focus = { ref: primary, "aria-describedby": "sp-outcome-title sp-description" };
  if (phase === "retrying") {
    return (
      <PlayerAction variant="secondary" {...focus} onClick={() => advance({ phase: "cancelled", reason })}>
        Cancel retry
      </PlayerAction>
    );
  }
  if (phase === "ended") {
    switch (reason) {
      case "Cleanup unconfirmed":
        return (
          <>
            <PlayerAction {...focus} onClick={() => advance({ phase: "closing", reason: "Connection lost" })}>
              Retry cleanup
            </PlayerAction>
            {onAbandon && (
              <PlayerAction
                variant="secondary"
                onClick={() => {
                  insights.end(reason);
                  onAbandon();
                }}
              >
                Exit simulation
              </PlayerAction>
            )}
          </>
        );
      case "Connection lost":
      case "Connection timed out":
        return (
          <>
            <PlayerAction
              {...focus}
              onClick={() => advance({ phase: "retrying", reason })}
              leading={<Icon name="retry" />}
            >
              Check PC
            </PlayerAction>
            <PlayerAction variant="secondary" onClick={onExit}>
              Back to home
            </PlayerAction>
          </>
        );
      case "Access revoked":
        return (
          <PlayerAction {...focus} onClick={onRevoke}>
            Return to pairing
          </PlayerAction>
        );
      case "Display unavailable":
        return (
          <PlayerAction {...focus} onClick={onReturnToHost}>
            Return to gaming PC
          </PlayerAction>
        );
    }
  }
  if (phase === "cancelled" || phase === "ended") {
    return (
      <PlayerAction {...focus} onClick={onExit}>
        {kind === "play" ? "Back to home" : "Back to PC picker"}
      </PlayerAction>
    );
  }
  return null;
}
