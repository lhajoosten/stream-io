import type { Ref } from "react";
import { Note, Measurements, Actions, Button } from "./Controls";
import { gpuMissLabels, type Choice, type LiveResult, type Role } from "./live";
import { connectionMeasurements, dxgiMeasurements, interruptedSteps, liveMeasurements } from "./liveEvidence";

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
    <ul className={`mt-2 grid gap-x-6 gap-y-1.5 text-sm ${columns}`} role="list">
      {rows.map(([label, value]) => (
        <li key={label} className="flex flex-wrap justify-between gap-x-2">
          <span>{label}</span>
          <strong className="tabular-nums">{value}</strong>
        </li>
      ))}
    </ul>
  );
}

type Complete = Extract<LiveResult, { reason: "complete" }>;
type Presentation = NonNullable<Complete["presentation"]>;

export function LiveResultView(props: Props) {
  const { role, choice, result, advice } = props;
  const complete = result.reason === "complete";
  return (
    <>
      <p>
        {"observation" in result && result.observation && (
          <strong>Stopped while {interruptedSteps[result.observation.step]}. </strong>
        )}
        {advice}
      </p>
      {complete && role === "laptop" && (
        <p>
          <strong>{result.saved ? "Preset saved for this pair." : "Saved preset unchanged."}</strong>
        </p>
      )}
      <ResultActions {...props} />
      <Measurements compact={complete} rows={liveMeasurements(role, choice, result)} />
      {complete && <CompleteResult role={role} result={result} />}
    </>
  );
}

function ResultActions(props: Props) {
  const { role, choice, result } = props;
  if (result.reason === "cleanup" || result.reason === "halted") return null;
  const recovery = "recovery" in result ? result.recovery : "none";
  const repeat = recovery === "retry";
  const restore = (repeat || recovery === "saved") && role === "laptop" && choice.preset !== "Saved";
  return (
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
      <RecoveryButtons {...props} repeat={repeat} restore={restore} />
    </>
  );
}

function RecoveryButtons({
  primary,
  review,
  clear,
  repeat,
  restore,
}: Props & { repeat: boolean; restore: boolean }) {
  return (
    <Actions align="end">
      <Button
        ref={repeat || restore ? undefined : primary}
        variant={repeat || restore ? "secondary" : "primary"}
        onClick={clear}
      >
        Back to presets
      </Button>
      {restore && (
        <Button
          ref={repeat ? undefined : primary}
          variant={repeat ? "secondary" : "primary"}
          onClick={() => review("saved")}
        >
          Review saved choice
        </Button>
      )}
      {repeat && (
        <Button ref={primary} onClick={() => review("same")}>
          Review retry
        </Button>
      )}
    </Actions>
  );
}

function CompleteResult({ role, result }: { role: Role; result: Complete }) {
  const presentation = role === "laptop" ? result.presentation : null;
  return (
    <>
      <Note>
        Full test rates include startup and shutdown between probes. GPU samples count intervals with activity
        for the local codec process. Sampling can miss work and cannot verify each picture.{" "}
        {presentationAdvice(role, presentation)}
      </Note>
      {presentation?.presenter === "d3d11" && <DxgiSections presentation={presentation} />}
      <ConnectionSection result={result} />
    </>
  );
}

function presentationAdvice(role: Role, presentation: Presentation | null) {
  if (role !== "laptop") return "See the laptop for decoded size and presentation counts.";
  return presentation?.presenter === "d3d11"
    ? "Active rate and gaps use accepted submissions. Acceptance does not confirm what appeared on screen."
    : "Active rate and gaps use software paints. Physical display timing is unknown.";
}

function DxgiSections({ presentation }: { presentation: Presentation }) {
  const { misses, dxgi } = presentation;
  return (
    <>
      <section
        aria-label="DXGI observations"
        className="space-y-2 border-t border-slate-300 pt-4 dark:border-slate-700"
      >
        <h2 className="font-bold">DXGI observations</h2>
        <MetricList rows={dxgiMeasurements(presentation)} />
        <Note>
          Refresh gaps cover only matched video presents with continuous DXGI statistics. Slot waits include
          immediate polls.
        </Note>
      </section>
      <section aria-label="D3D11 misses" className="space-y-2">
        <h2 className="font-bold">
          D3D11 misses · {misses ? misses.reduce((sum, n) => sum + n, 0) : "Unavailable"}
        </h2>
        {misses && (
          <>
            <MetricList compact rows={gpuMissLabels.map((label, index) => [label, String(misses[index])])} />
            <Note>
              {dxgi
                ? `Of ${misses[0]} slot readiness misses, ${dxgi.expired} ran out of time and ${dxgi.wakeLimit} reached the wake limit.`
                : "Slot readiness details unavailable."}
            </Note>
          </>
        )}
      </section>
    </>
  );
}

function ConnectionSection({ result }: { result: Complete }) {
  return (
    <section
      aria-label="Connection measurements"
      className="space-y-2 border-t border-slate-300 pt-4 dark:border-slate-700"
    >
      <h2 className="font-bold">
        Connection
        {result.network && ` · ${result.network.samples} picture${result.network.samples === 1 ? "" : "s"}`}
      </h2>
      <MetricList rows={connectionMeasurements(result)} />
      <Note>
        Exchange latency includes decoder handoff and acknowledgement waits. Handoff runs from laptop receipt
        to the start of the reply. Jitter compares send and arrival gaps and can include app delays. TCP RTT
        is this device’s final round-trip estimate. Resent bytes cannot establish packet loss.
      </Note>
    </section>
  );
}
