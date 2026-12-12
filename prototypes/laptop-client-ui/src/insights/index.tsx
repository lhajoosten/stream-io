import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Icon } from "../Icon";
import { Button } from "../ui/Button";
import { examples, explain, replay, type Example } from "./examples";
import { retentionMs, type Reading } from "./history";
import {
  Measurements,
  RecentRates,
  ageLabel,
  duration,
  kindLabel,
  report,
  reportHeading,
  caption,
  note,
} from "./Metrics";
import type { Insights } from "./useInsights";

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

const context = `${caption} flex flex-wrap items-center justify-between gap-x-2.5 gap-y-1`;

// CSS zoom can make the modal containing block shorter than 100dvh.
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
      className={`${report} @container m-auto w-[min(568px,100%-24px)] max-h-[calc(min(100%,100dvh)-24px)] max-w-none overscroll-contain rounded-[18px] border border-line bg-panel p-0 shadow-panel backdrop:bg-slate-950/70 forced-colors:border-[ButtonText]`}
      aria-labelledby="ins-title"
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
    >
      <div className="sticky top-0 z-10 flex items-center justify-between gap-2 border-b border-line bg-panel py-2.5 pr-3 pl-[clamp(16px,4vw,26px)] forced-colors:border-[ButtonText]">
        <h2 className={reportHeading} id="ins-title">
          Diagnostics
        </h2>
        <Button
          variant="quiet"
          className="grid min-h-11 w-11 place-items-center rounded-lg border! border-transparent text-foreground! hover:border-muted hover:bg-surface forced-colors:border-[ButtonText]"
          onClick={onClose}
          aria-label="Close diagnostics"
        >
          <Icon name="close" />
        </Button>
      </div>
      <div className="px-[clamp(16px,4vw,26px)] pt-4 pb-5.5">
        <label className="mb-4 flex items-center justify-between gap-4 font-medium text-muted max-[521px]:gap-2">
          <span>View</span>
          <select
            className="min-h-11 min-w-0 flex-1 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-foreground hover:border-muted focus-visible:outline-3 focus-visible:outline-offset-3 focus-visible:outline-focus forced-colors:border-[ButtonText]"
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
            <div className={context}>
              <span>{script ? "Scripted example" : kindLabel(reading.kind)} · Playing</span>
              <span>Health · {script?.health ?? "Unknown"}</span>
            </div>
            <div className="mt-2.5 rounded-xl border border-line bg-selected px-4.5 py-4 max-[521px]:p-3 forced-colors:border-[ButtonText]">
              <div className={context}>
                <span className="flex items-center gap-2 *:size-4">
                  <Icon name="clock" />
                  {mark ? "Marked at " : ""}
                  {duration(reading.elapsedMs)}
                </span>
                <span>{ageLabel(reading, !!mark)}</span>
              </div>
              <div aria-live="polite">
                <h3 className="mt-2 mb-0.5 text-lg font-semibold tracking-tight text-accent">{title}</h3>
                <p>{guidance}</p>
              </div>
            </div>
            <RecentRates reading={reading} example={!!script} />
            <Measurements reading={reading} example={!!script} />
            {script ? (
              <p className={note}>
                <Icon name="info" />
                Example only. These numbers stay separate from your session and its summary.
              </p>
            ) : (
              <div className="flex items-center gap-4 @max-[521px]:flex-col @max-[521px]:items-stretch @max-[521px]:gap-2">
                <Button
                  className="flex-none @max-[521px]:scroll-mb-16"
                  onClick={mark ? clearMark : markNow}
                  leading={<Icon name={mark ? "play" : "clock"} />}
                >
                  {mark ? "Return to now" : "Mark a stutter"}
                </Button>
                <p className={caption} role="status">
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
