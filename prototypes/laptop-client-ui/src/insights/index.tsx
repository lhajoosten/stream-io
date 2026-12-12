import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Icon } from "../Icon";
import { Button } from "../ui/Button";
import { examples, explain, replay, type Example } from "./examples";
import { retentionMs, type Reading } from "./history";
import { Measurements, RecentRates, ageLabel, duration, kindLabel } from "./Metrics";
import type { Insights } from "./useInsights";
import "./insights.css";

export { LastSession } from "./LastSession";
export { useInsights, type Insights } from "./useInsights";

function expiresAt(mark: Reading) {
  return (mark.intervals[0]?.elapsedMs ?? mark.elapsedMs) + retentionMs;
}

// Playback owns one mark across dialog visits. Only the open dialog polls.
export function useDiagnostics(inspect: Insights["inspect"]) {
  const [live, setLive] = useState<Reading>();
  const [mark, setMark] = useState<Reading>();
  const active = !!live;
  useEffect(() => {
    if (!active) return;
    const timer = window.setInterval(() => setLive(inspect()), 500);
    return () => window.clearInterval(timer);
  }, [active, inspect]);

  useEffect(() => {
    if (!mark) return;
    const now = inspect();
    const remaining = now ? expiresAt(mark) - now.elapsedMs : 0;
    const timer = window.setTimeout(() => setMark(undefined), Math.ceil(remaining));
    return () => window.clearTimeout(timer);
  }, [mark, inspect]);

  return {
    live,
    mark,
    open: () => {
      const current = inspect();
      // Background tabs can delay timer delivery.
      if (mark && (!current || current.elapsedMs >= expiresAt(mark))) setMark(undefined);
      setLive(current);
    },
    close: () => setLive(undefined),
    markNow: () => setMark(inspect()),
    clearMark: () => setMark(undefined),
  };
}

export function Diagnostics({
  readings,
  onClose,
}: {
  readings: ReturnType<typeof useDiagnostics>;
  onClose: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [example, setExample] = useState<Example | "">("");
  const { live, mark, clearMark, markNow } = readings;

  useLayoutEffect(() => {
    const panel = dialog.current!;
    panel.showModal();
    return () => panel.close();
  }, []);

  const script = useMemo(() => (example ? replay(example) : undefined), [example]);
  const reading = script?.reading ?? mark ?? live;
  const [title, guidance] = reading ? explain(reading, !!script, !!mark) : [];
  return (
    <dialog
      ref={dialog}
      className="ins-dialog"
      aria-labelledby="ins-title"
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
    >
      <div className="ins-head sticky top-0 flex items-center justify-between gap-2 bg-panel">
        <h2 id="ins-title">Diagnostics</h2>
        <Button
          variant="quiet"
          className="ins-close grid min-h-11 w-11 place-items-center"
          onClick={onClose}
          aria-label="Close diagnostics"
        >
          <Icon name="close" />
        </Button>
      </div>
      <div className="ins-body">
        <label className="ins-select mb-4 flex items-center justify-between gap-4">
          <span>View</span>
          <select
            value={example}
            onChange={(event) => {
              setExample(event.currentTarget.value as Example | "");
              clearMark();
            }}
          >
            <option value="">Current session</option>
            <optgroup label="Scripted examples">
              {Object.keys(examples).map((name) => (
                <option key={name}>{name}</option>
              ))}
            </optgroup>
          </select>
        </label>
        {reading ? (
          <>
            <div className="ins-context flex flex-wrap items-center justify-between gap-x-2.5 gap-y-1">
              <span>{script ? "Scripted example" : kindLabel(reading.kind)} · Playing</span>
              <span>Health · {script?.health ?? "Unknown"}</span>
            </div>
            <div className="ins-advice">
              <div className="ins-context flex flex-wrap items-center justify-between gap-x-2.5 gap-y-1">
                <span>
                  <Icon name="clock" />
                  {mark ? "Marked at " : ""}
                  {duration(reading.elapsedMs)}
                </span>
                <span>{ageLabel(reading, !!mark)}</span>
              </div>
              <div aria-live="polite">
                <h3>{title}</h3>
                <p>{guidance}</p>
              </div>
            </div>
            <RecentRates reading={reading} example={!!script} />
            <Measurements reading={reading} example={!!script} />
            {script ? (
              <p className="ins-note flex items-start gap-2">
                <Icon name="info" />
                Example only. These numbers stay separate from your session and its summary.
              </p>
            ) : (
              <div className="ins-mark flex items-center gap-4">
                <Button
                  onClick={mark ? clearMark : markNow}
                  leading={<Icon name={mark ? "play" : "clock"} />}
                >
                  {mark ? "Return to now" : "Mark a stutter"}
                </Button>
                <p role="status">
                  {mark
                    ? `Marked at ${duration(mark.elapsedMs)}. Playback continues.`
                    : "Freeze recent counts here. No screen or sound is recorded."}
                </p>
              </div>
            )}
          </>
        ) : (
          <p>No active session</p>
        )}
      </div>
    </dialog>
  );
}
