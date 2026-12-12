import { useEffect, useRef } from "react";
import { Icon } from "../Icon";
import { Actions } from "../ui/Actions";
import { Button } from "../ui/Button";
import { Panel } from "../ui/Panel";
import { duration, formatRate, kindLabel } from "./Metrics";
import type { Insights } from "./useInsights";

export function LastSession({
  insights,
  onBack,
  onCheck,
}: {
  insights: Insights;
  onBack: () => void;
  onCheck?: () => void;
}) {
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    heading.current?.focus();
  }, []);
  const { summary } = insights;
  return (
    <section className="ins-summary" aria-labelledby="ins-last">
      <h1 id="ins-last" tabIndex={-1} ref={heading}>
        Last session
      </h1>
      {summary ? (
        <Panel
          className="ins-card my-[18px]"
          header={
            <div className="ins-end flex flex-col items-start gap-1">
              <p>{kindLabel(summary.kind)}</p>
              <h2>{summary.reason}</h2>
            </div>
          }
        >
          <dl>
            <div>
              <dt>Elapsed time</dt>
              <dd>{duration(summary.elapsedMs)}</dd>
            </div>
            <div>
              <dt>Interruptions</dt>
              <dd>{summary.interruptions ?? "Unknown"}</dd>
            </div>
            <div>
              <dt>Actual resolution</dt>
              <dd>Unavailable</dd>
            </div>
            <div>
              <dt>Distinct presentation rate</dt>
              <dd>Unavailable</dd>
            </div>
            <div>
              <dt>Capture-to-presentation latency</dt>
              <dd>Unavailable</dd>
            </div>
          </dl>
          <div className="ins-coverage">
            <p>
              {summary.observedMs
                ? `Local animation averaged ${formatRate((summary.updates * 1000) / summary.observedMs)} updates/s over ${(summary.observedMs / 1000).toFixed(1)} s of samples.`
                : "No local animation samples."}{" "}
              This preview cannot verify video performance.
            </p>
            <p>
              There were no matched video frames or calibrated clocks to measure latency or its uncertainty.
            </p>
          </div>
        </Panel>
      ) : (
        <p>No recent session</p>
      )}
      <p className="ins-note flex items-start gap-2">
        <Icon name="info" />
        Only this summary stays in memory. A new test or play session, reload or exit clears it. Nothing is
        saved or sent.
      </p>
      {onCheck && <p>Check your saved PC, then connect again and approve sharing on the gaming PC.</p>}
      <Actions className="ins-actions mt-5">
        {onCheck && <Button onClick={onCheck}>Check PC</Button>}
        <Button variant={onCheck ? "secondary" : "primary"} onClick={onBack}>
          Back to home
        </Button>
        {summary && (
          <Button
            variant="secondary"
            onClick={() => {
              insights.clear();
              onBack();
            }}
          >
            Clear
          </Button>
        )}
      </Actions>
    </section>
  );
}
