import type { Ref } from "react";
import { SetupIcon } from "./SetupIcon";
import {
  durationLabels,
  bitrateLabels,
  effectiveMbps,
  type Bitrate,
  profiles,
  type Display,
  type Duration,
  type Profile,
  type Source,
} from "./desktop";

const row = "grid min-w-0 items-center gap-2 sm:grid-cols-[clamp(8rem,27%,12rem)_minmax(0,1fr)]";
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
            className="min-h-11 min-w-0 scroll-mt-20 rounded-xl border border-slate-400 bg-white px-3 text-sm font-semibold focus-visible:outline-2 focus-visible:outline-offset-2 sm:flex-1 dark:border-slate-600 dark:bg-slate-900"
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
  name: "resolution" | "duration" | "bitrate";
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
  const columns =
    name === "duration"
      ? "min-[24rem]:grid-cols-2 md:grid-cols-4"
      : name === "bitrate"
        ? "min-[24rem]:grid-cols-[minmax(0,1.4fr)_minmax(0,1fr)_minmax(0,1fr)]"
        : values.length === 3
          ? "min-[24rem]:grid-cols-3"
          : "min-[24rem]:grid-cols-2";
  return (
    <div className={`grid min-w-0 gap-1 rounded-xl bg-slate-100 p-1 dark:bg-slate-950/75 ${columns}`}>
      {values.map((choice) => (
        <label
          key={choice}
          className={`group relative flex min-h-10 cursor-pointer items-center justify-center gap-1 rounded-lg border border-transparent px-1 py-1 text-center text-sm font-semibold hover:bg-slate-200 has-checked:border-teal-600 has-checked:bg-white has-checked:text-teal-800 has-checked:shadow-sm has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-disabled:cursor-default has-disabled:text-slate-500 dark:hover:bg-slate-800 dark:has-checked:border-teal-400 dark:has-checked:bg-teal-950 dark:has-checked:text-teal-200 dark:has-disabled:text-slate-400 forced-colors:has-checked:outline ${name === "duration" ? "md:pr-3 md:text-xs" : ""}`}
        >
          <input
            type="radio"
            name={name}
            className="absolute inset-0 size-full cursor-pointer opacity-0 disabled:cursor-default"
            checked={choice === value}
            disabled={disabled?.(choice)}
            onChange={() => change(choice)}
          />
          <span
            className={
              name === "duration"
                ? "hidden shrink-0 group-has-checked:block md:absolute md:top-2 md:right-0 md:scale-50"
                : "hidden shrink-0 group-has-checked:block"
            }
          >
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
  bitrate: Bitrate;
  changeBitrate: (bitrate: Bitrate) => void;
  changeDuration: (duration: Duration) => void;
  changeProfile: (profile: Profile) => void;
  highResolution: boolean;
};

export function StreamOptions({
  duration,
  profile,
  bitrate,
  changeBitrate,
  changeDuration,
  changeProfile,
  highResolution,
}: StreamProps) {
  const normal = `60 fps · ${effectiveMbps("1080p", bitrate)} Mbps`;
  const fast = `120 fps · ${effectiveMbps("1440p120", bitrate)} Mbps`;
  const mismatch = !highResolution && profile !== "1080p";
  const scaled = profile === "1600p120" || profile === "1800p120";
  return (
    <>
      <div
        role="radiogroup"
        aria-labelledby="resolution"
        aria-describedby="profile-note"
        className="space-y-[calc(0.25rem+var(--desktop-spacing)/2)]"
      >
        <div className={row}>
          <div>
            <span className={caption} id="resolution">
              <SetupIcon name="resolution" />
              Stream resolution
            </span>
            <p className="text-sm sm:ml-7">{normal}</p>
          </div>
          <Segments<Profile>
            name="resolution"
            values={["1080p", "1440p"]}
            label={(choice) => (choice === "1080p" ? "1080p" : "1440p · Experimental")}
            description={normal}
            value={profile}
            disabled={(choice) => !highResolution && choice !== "1080p"}
            change={changeProfile}
          />
        </div>
        <div className={row}>
          <div className="text-sm sm:ml-7">
            <p className="font-semibold text-teal-700 dark:text-teal-300">Experimental</p>
            <p>{fast}</p>
          </div>
          <Segments<Profile>
            name="resolution"
            values={["1440p120", "1600p120", "1800p120"]}
            label={(choice) => profiles[choice].label}
            description={`${fast} · Experimental`}
            value={profile}
            disabled={() => !highResolution}
            change={changeProfile}
          />
        </div>
      </div>
      <div className="grid gap-3 md:grid-cols-[minmax(0,1.25fr)_minmax(0,1fr)]">
        <div className="min-w-0 space-y-1" role="radiogroup" aria-labelledby="duration">
          <span className={caption} id="duration">
            <SetupIcon name="duration" />
            Duration
          </span>
          <Segments<Duration>
            name="duration"
            values={["1m", "5m", "15m", "60m"]}
            label={(choice) => durationLabels[choice]}
            value={duration}
            change={changeDuration}
          />
        </div>
        <div
          className="min-w-0 space-y-1"
          role="radiogroup"
          aria-labelledby="bitrate"
          aria-describedby="bitrate-note"
        >
          <div className="flex flex-wrap items-baseline gap-x-3">
            <span className={caption} id="bitrate">
              Bitrate
            </span>
            <span className="text-sm" id="bitrate-note">
              120 and 240 Mbps are experimental
            </span>
          </div>
          <Segments<Bitrate>
            name="bitrate"
            values={["default", "120", "240"]}
            label={(choice) => bitrateLabels[choice]}
            value={bitrate}
            change={changeBitrate}
          />
        </div>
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
            ? "Match all settings on both PCs. Video scales from 2560 × 1440 with black bars. Actual rates vary."
            : profiles[profile].fps === 120
              ? "Match all settings on both PCs. Requires a 2560 × 1440 PC display. Actual rates vary."
              : "Match all settings on both PCs. Above 1080p needs a 2560 × 1440 PC display. Actual rates vary."}
      </p>
    </>
  );
}
