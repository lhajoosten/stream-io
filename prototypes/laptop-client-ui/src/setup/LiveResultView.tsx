import { Heading, Note, Measurements, Actions, Button } from "./Controls";
import { type Choice, type LiveResult, type Role } from "./live";
import { liveMeasurements, liveOutcome } from "./liveEvidence";

type Props = {
  role: Role;
  choice: Choice;
  result: LiveResult;
  clear: (restore: boolean) => void;
};

export function LiveResultView({ role, choice, result, clear }: Props) {
  const [title, advice] = liveOutcome(result);
  const blocked = result.reason === "cleanup" || result.reason === "halted";
  const complete = result.reason === "complete";
  const laptop = role === "laptop";
  return (
    <>
      <Heading>{title}</Heading>
      <p>{advice}</p>
      {complete && laptop && (
        <p>
          <strong>{result.saved ? "Preset saved for this pair." : "Saved preset unchanged."}</strong>
        </p>
      )}
      {!blocked && (
        <>
          <p>Verify the encoder, player and listener have closed on both devices before a new test.</p>
          <Actions>
            <Button onClick={() => clear(false)}>Back to presets</Button>
            {!complete && laptop && choice.preset !== "Saved" && (
              <Button variant="secondary" onClick={() => clear(true)}>
                Review saved choice
              </Button>
            )}
          </Actions>
        </>
      )}
      <Measurements rows={liveMeasurements(role, choice, result)} />
      {complete && (
        <Note>
          Rates use the laptop interval from the opening probe through player shutdown to the final probe,
          including waits. Payload counts compressed pictures only.{" "}
          {laptop
            ? "Each picture earns at most one software paint. Physical display timing is unknown."
            : "See the laptop for decoded size and software paints."}
        </Note>
      )}
    </>
  );
}
