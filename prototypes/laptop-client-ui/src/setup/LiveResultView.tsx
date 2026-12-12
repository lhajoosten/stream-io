import type { Ref } from "react";
import { Note, Measurements, Actions, Button } from "./Controls";
import { gpuMissLabels, type Choice, type LiveResult, type Role } from "./live";
import { connectionMeasurements, interruptedSteps, liveMeasurements } from "./liveEvidence";

type Props = {
  role: Role;
  choice: Choice;
  result: LiveResult;
  advice: string;
  primary: Ref<HTMLButtonElement>;
  review: (mode: "same" | "saved") => void;
  clear: () => void;
};

function MetricList({
  rows,
  compact = false,
}: {
  rows: readonly (readonly [string, string])[];
  compact?: boolean;
}) {
  const columns = compact ? "sm:grid-cols-2 md:grid-cols-3" : "md:grid-cols-2";
  return (
    <ul className={`mt-2 grid gap-x-8 gap-y-1 ${columns}`} role="list">
      {rows.map(([label, value]) => (
        <li key={label} className="flex flex-wrap justify-between gap-x-2">
          <span>{label}</span>
          <strong className="tabular-nums">{value}</strong>
        </li>
      ))}
    </ul>
  );
}

export function LiveResultView({ role, choice, result, advice, primary, review, clear }: Props) {
  const blocked = result.reason === "cleanup" || result.reason === "halted";
  const complete = result.reason === "complete";
  const laptop = role === "laptop";
  const presentation = complete && laptop ? result.presentation : null;
  const misses = presentation?.misses;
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
      {presentation?.presenter === "d3d11" && (
        <section aria-label="D3D11 misses">
          <strong>D3D11 misses · {misses ? misses.reduce((sum, n) => sum + n, 0) : "Unavailable"}</strong>
          {misses && (
            <MetricList compact rows={gpuMissLabels.map((label, index) => [label, String(misses[index])])} />
          )}
        </section>
      )}
      {complete && (
        <Note>
          The full test runs from the opening probe through player shutdown to the final probe. Payload rate
          covers compressed pictures over that interval.{" "}
          {!laptop
            ? "See the laptop for decoded size and presentation counts."
            : presentation?.presenter === "d3d11"
              ? "Active rate measures the intervals between the first and last accepted submissions, counting each picture once. Acceptance does not confirm that the screen showed it."
              : "Active rate measures the intervals between the first and last software paints, counting each picture once. Physical display timing is unknown."}
        </Note>
      )}
      {complete && (
        <section
          aria-label="Connection measurements"
          className="space-y-2 border-t border-slate-300 pt-4 dark:border-slate-700"
        >
          <strong>
            Connection
            {result.network &&
              ` · ${result.network.samples} picture${result.network.samples === 1 ? "" : "s"}`}
          </strong>
          <MetricList rows={connectionMeasurements(result)} />
          <Note>
            Exchange latency includes decoder handoff and acknowledgement waits. Jitter compares the spacing
            of consecutive pictures at send and arrival. TCP bytes resent by this device cannot establish a
            packet loss percentage.
          </Note>
        </section>
      )}
    </>
  );
}
