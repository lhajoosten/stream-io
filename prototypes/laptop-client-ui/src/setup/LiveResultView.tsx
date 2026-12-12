import type { Ref } from "react";
import { Note, Measurements, Actions, Button } from "./Controls";
import { type Choice, type LiveResult, type Role } from "./live";
import { interruptedSteps, liveMeasurements } from "./liveEvidence";

type Props = {
  role: Role;
  choice: Choice;
  result: LiveResult;
  advice: string;
  primary: Ref<HTMLButtonElement>;
  review: (mode: "same" | "saved") => void;
  clear: () => void;
};

export function LiveResultView({ role, choice, result, advice, primary, review, clear }: Props) {
  const blocked = result.reason === "cleanup" || result.reason === "halted";
  const complete = result.reason === "complete";
  const laptop = role === "laptop";
  const recovery = "recovery" in result ? result.recovery : "none";
  const repeat = recovery === "retry";
  const restore = (repeat || recovery === "saved") && laptop && choice.preset !== "Saved";
  return (
    <>
      <p>
        {"observation" in result && result.observation && (
          <strong>Stopped while {interruptedSteps[result.observation.step]}. </strong>
        )}
        {advice}
      </p>
      {complete && laptop && (
        <p>
          <strong>{result.saved ? "Preset saved for this pair." : "Saved preset unchanged."}</strong>
        </p>
      )}
      {!blocked && (
        <>
          <p>Verify the encoder, player and listener have closed on both devices before a new test.</p>
          {(repeat || restore) && (
            <Note>
              {repeat
                ? `You can try ${choice.preset} once more with fresh approval for this pair.`
                : `The ${choice.preset} test failed.`}
              {restore &&
                " Saved looks up this pair’s last working preset when you start. If unavailable, the test stops."}
            </Note>
          )}
          <Actions>
            {repeat && (
              <Button ref={primary} onClick={() => review("same")}>
                Review retry
              </Button>
            )}
            {restore && (
              <Button
                ref={repeat ? undefined : primary}
                variant={repeat ? "secondary" : "primary"}
                onClick={() => review("saved")}
              >
                Review saved choice
              </Button>
            )}
            <Button
              ref={repeat || restore ? undefined : primary}
              variant={repeat || restore ? "secondary" : "primary"}
              onClick={clear}
            >
              Back to presets
            </Button>
          </Actions>
        </>
      )}
      <Measurements rows={liveMeasurements(role, choice, result)} />
      {complete && (
        <Note>
          Rates use the laptop interval from the opening probe through player shutdown to the final probe,
          including waits. Payload counts compressed pictures only.{" "}
          {!laptop
            ? "See the laptop for decoded size and presentation counts."
            : result.presentation?.presenter === "d3d11"
              ? "Each picture counts once at most when DXGI accepts a submission. Acceptance does not confirm that the screen showed it."
              : "Each picture earns at most one software paint. Physical display timing is unknown."}
        </Note>
      )}
    </>
  );
}
