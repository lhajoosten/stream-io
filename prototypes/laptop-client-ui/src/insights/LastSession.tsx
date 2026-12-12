import { useEffect, useRef } from "react";
import { pageTitle } from "../everyday/Layout";
import { Icon } from "../Icon";
import { Actions } from "../ui/Actions";
import { Button } from "../ui/Button";
import { Panel } from "../ui/Panel";
import {
  duration,
  formatRate,
  kindLabel,
  Measurement,
  report,
  reportHeading,
  caption,
  note,
} from "./Metrics";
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
    <section className={`${report} mx-auto my-[clamp(20px,4dvh,38px)] max-w-170`} aria-labelledby="ins-last">
      <h1 className={`${pageTitle} w-fit`} id="ins-last" tabIndex={-1} ref={heading}>
        Last session
      </h1>
      {summary ? (
        <Panel
          className="ins-card my-4.5"
          header={
            <div className="flex flex-col items-start gap-1 rounded-t-2xl border-b border-line bg-selected px-4.5 py-4 forced-colors:border-[ButtonText]">
              <p className="font-semibold text-accent">{kindLabel(summary.kind)}</p>
              <h2 className={reportHeading}>{summary.reason}</h2>
            </div>
          }
        >
          <dl className="mx-4.5 my-1.5 divide-y divide-line">
            <Measurement label="Elapsed time">{duration(summary.elapsedMs)}</Measurement>
            <Measurement label="Interruptions">{summary.interruptions ?? "Unknown"}</Measurement>
            <Measurement label="Actual resolution">Unavailable</Measurement>
            <Measurement label="Distinct presentation rate">Unavailable</Measurement>
            <Measurement label="Capture-to-presentation latency">Unavailable</Measurement>
          </dl>
          <div className={`${caption} space-y-1.5 border-t border-line px-4.5 py-3.5`}>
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
      <p className={note}>
        <Icon name="info" />
        Only this summary stays in memory. A new test or play session, reload or exit clears it. Nothing is
        saved or sent.
      </p>
      {onCheck && (
        <p className="mt-4">Check your saved PC, then connect again and approve sharing on the gaming PC.</p>
      )}
      <Actions className="mt-5 max-[521px]:flex-col max-[521px]:items-stretch min-[521px]:gap-2">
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
