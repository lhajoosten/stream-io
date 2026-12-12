import type { Ref } from "react";
import { SetupIcon } from "./SetupIcon";
import { durationLabels, type Display, type Duration, type Resolution, type Source } from "./desktop";

const row = "grid min-w-0 items-center gap-2 sm:grid-cols-[12rem_minmax(0,1fr)]";
const caption = "flex items-center gap-2.5 font-semibold text-slate-800 dark:text-slate-100";
const refreshButton =
  "inline-flex min-h-11 cursor-pointer items-center justify-center gap-2 rounded-xl border border-slate-300 px-3 text-sm font-semibold text-slate-900 hover:bg-slate-100 focus-visible:outline-2 focus-visible:outline-offset-2 dark:border-slate-600 dark:text-white dark:hover:bg-slate-800";

type DisplayProps = {
  ref: Ref<HTMLSelectElement>;
  displays?: Display[];
  source?: Source;
  select: (source?: Source) => void;
  find: () => void;
};

export function DisplayPicker({ ref, displays, source, select, find }: DisplayProps) {
  return (
    <div className={row}>
      <div>
        <div className={caption} id="display-label">
          <SetupIcon name="monitor" />
          Display
        </div>
        {source && (
          <p className="text-sm tabular-nums sm:ml-7" id="source-size">
            {source.display.width} × {source.display.height}
          </p>
        )}
      </div>
      <div className="flex min-w-0 flex-col gap-2 sm:flex-row sm:items-center">
        {displays?.length ? (
          <select
            className="min-h-11 min-w-0 rounded-xl border border-slate-400 bg-white px-3 text-sm font-semibold focus-visible:outline-2 focus-visible:outline-offset-2 sm:flex-1 dark:border-slate-600 dark:bg-slate-900"
            ref={ref}
            aria-labelledby="display-label"
            aria-describedby={source ? "source-size" : undefined}
            value={source?.index ?? ""}
            onChange={(event) => {
              const index = event.target.selectedIndex - 1;
              const display = displays[index];
              select(display ? { display, index } : undefined);
            }}
          >
            <option value="">Choose a display</option>
            {displays.map((display, index) => (
              <option key={display.number} value={index}>
                Display {display.number}
              </option>
            ))}
          </select>
        ) : (
          <div role="status" className="flex-1 text-sm">
            {displays
              ? "No supported displays found. Check the NVIDIA adapter and 8-bit SDR display mode (1080p or 1440p)."
              : "Check available displays without capturing your screen."}
          </div>
        )}
        <button
          type="button"
          className={
            displays?.length
              ? refreshButton
              : "inline-flex min-h-11 cursor-pointer items-center justify-center gap-2 rounded-xl bg-teal-700 px-4 text-sm font-semibold text-white hover:bg-teal-800 focus-visible:outline-2 focus-visible:outline-offset-2 dark:bg-teal-300 dark:text-slate-950 dark:hover:bg-teal-200 forced-colors:border"
          }
          onClick={find}
        >
          <SetupIcon name={displays ? "refresh" : "search"} />
          {displays ? "Refresh displays" : "Find displays"}
        </button>
      </div>
    </div>
  );
}

type Options<T extends string> = {
  name: "resolution" | "duration";
  label: string;
  values: readonly T[];
  labels: Record<T, string>;
  value: T;
  disabled?: T;
  change: (choice: T) => void;
};

function Segments<T extends string>({ name, label, values, labels, value, disabled, change }: Options<T>) {
  return (
    <div className={row} role="radiogroup" aria-labelledby={name}>
      <span className={caption} id={name}>
        <SetupIcon name={name} />
        {label}
      </span>
      <div className="grid gap-1 rounded-xl bg-slate-100 p-1 sm:grid-cols-2 dark:bg-slate-950/75">
        {values.map((choice) => (
          <label
            key={choice}
            className="group relative flex min-h-10 cursor-pointer items-center justify-center gap-1 rounded-lg border border-transparent px-1.5 py-1 text-center text-sm font-semibold hover:bg-slate-200 has-checked:border-teal-600 has-checked:bg-white has-checked:text-teal-800 has-checked:shadow-sm has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-disabled:cursor-default has-disabled:text-slate-500 dark:hover:bg-slate-800 dark:has-checked:border-teal-400 dark:has-checked:bg-teal-950 dark:has-checked:text-teal-200 dark:has-disabled:text-slate-400 forced-colors:has-checked:outline"
          >
            <input
              type="radio"
              name={name}
              className="absolute inset-0 size-full cursor-pointer opacity-0 disabled:cursor-default"
              checked={choice === value}
              disabled={choice === disabled}
              onChange={() => change(choice)}
            />
            <span className="hidden shrink-0 group-has-checked:block">
              <SetupIcon name="check" />
            </span>
            <span>{labels[choice]}</span>
          </label>
        ))}
      </div>
    </div>
  );
}

type StreamProps = {
  duration: Duration;
  resolution: Resolution;
  changeDuration: (duration: Duration) => void;
  changeResolution: (resolution: Resolution) => void;
  highResolution: boolean;
};

export function StreamOptions({
  duration,
  resolution,
  changeDuration,
  changeResolution,
  highResolution,
}: StreamProps) {
  const mismatch = !highResolution && resolution === "1440p";
  return (
    <>
      <Segments
        name="resolution"
        label="Stream resolution"
        values={["1080p", "1440p"]}
        labels={{ "1080p": "1080p", "1440p": "1440p · Experimental" }}
        value={resolution}
        disabled={highResolution ? undefined : "1440p"}
        change={changeResolution}
      />
      <Segments
        name="duration"
        label="Duration"
        values={["trial", "session"]}
        labels={durationLabels}
        value={duration}
        change={changeDuration}
      />
      <p className="flex items-start gap-2 text-sm" role={mismatch ? "alert" : undefined}>
        <SetupIcon name="info" />
        {mismatch
          ? "Select a 2560 × 1440 display or choose 1080p on both devices."
          : "Match resolution and duration on both devices. 1440p requires a 2560 × 1440 PC display."}
      </p>
    </>
  );
}
