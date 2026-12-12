import type { Ref } from "react";
import { SetupIcon } from "./SetupIcon";
import { durationLabels, profiles, type Display, type Duration, type Profile, type Source } from "./desktop";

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
  values: readonly T[];
  label: (choice: T) => string;
  description?: string;
  value: T;
  disabled?: (choice: T) => boolean;
  change: (choice: T) => void;
};

function Segments<T extends string>({
  name,
  label,
  description,
  values,
  value,
  disabled,
  change,
}: Options<T>) {
  return (
    <div
      className={
        values.length === 3
          ? "grid gap-1 rounded-xl bg-slate-100 p-1 sm:grid-cols-3 dark:bg-slate-950/75"
          : "grid gap-1 rounded-xl bg-slate-100 p-1 sm:grid-cols-2 dark:bg-slate-950/75"
      }
    >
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
            disabled={disabled?.(choice)}
            onChange={() => change(choice)}
          />
          <span className="hidden shrink-0 group-has-checked:block">
            <SetupIcon name="check" />
          </span>
          <span>
            {label(choice)}
            {description && <span className="sr-only"> · {description}</span>}
          </span>
        </label>
      ))}
    </div>
  );
}

type StreamProps = {
  duration: Duration;
  profile: Profile;
  changeDuration: (duration: Duration) => void;
  changeProfile: (profile: Profile) => void;
  highResolution: boolean;
};

export function StreamOptions({
  duration,
  profile,
  changeDuration,
  changeProfile,
  highResolution,
}: StreamProps) {
  const mismatch = !highResolution && profile !== "1080p";
  const scaled = profile === "1600p120" || profile === "1800p120";
  return (
    <>
      <div
        role="radiogroup"
        aria-labelledby="resolution"
        aria-describedby="profile-note"
        className="space-y-1"
      >
        <div className={row}>
          <div>
            <span className={caption} id="resolution">
              <SetupIcon name="resolution" />
              Stream resolution
            </span>
            <p className="text-sm sm:ml-7">60 fps · 8 Mbps</p>
          </div>
          <Segments<Profile>
            name="resolution"
            values={["1080p", "1440p"]}
            label={(choice) => (choice === "1080p" ? "1080p" : "1440p · Experimental")}
            description="60 fps · 8 Mbps"
            value={profile}
            disabled={(choice) => !highResolution && choice !== "1080p"}
            change={changeProfile}
          />
        </div>
        <div className={row}>
          <div className="text-sm sm:ml-7">
            <p className="font-semibold text-teal-700 dark:text-teal-300">Experimental</p>
            <p>120 fps · 60 Mbps</p>
          </div>
          <Segments<Profile>
            name="resolution"
            values={["1440p120", "1600p120", "1800p120"]}
            label={(choice) => profiles[choice].label}
            description="120 fps · 60 Mbps · Experimental"
            value={profile}
            disabled={() => !highResolution}
            change={changeProfile}
          />
        </div>
      </div>
      <div className={row} role="radiogroup" aria-labelledby="duration">
        <span className={caption} id="duration">
          <SetupIcon name="duration" />
          Duration
        </span>
        <Segments<Duration>
          name="duration"
          values={["trial", "session"]}
          label={(choice) => durationLabels[choice]}
          value={duration}
          change={changeDuration}
        />
      </div>
      <p
        id="profile-note"
        className="flex items-start gap-2 text-sm"
        role={mismatch ? "alert" : undefined}
        aria-live="polite"
      >
        <SetupIcon name="info" />
        {mismatch
          ? "Select a 2560 × 1440 display or choose 1080p on both devices."
          : scaled
            ? "Match both devices. Video scales from 2560 × 1440 with black bars. Actual fps may vary."
            : profiles[profile].fps === 120
              ? "Match both devices. Requires a 2560 × 1440 PC display. Actual fps may vary."
              : "Match settings on both devices. Experimental modes need a 2560 × 1440 PC display."}
      </p>
    </>
  );
}
