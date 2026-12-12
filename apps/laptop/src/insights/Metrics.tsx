import { Icon } from "../Icon";
import { sampleAge, rate, stale, type Kind, type Reading } from "./history";

export const report = "wrap-anywhere text-sm leading-normal text-foreground tabular-nums";
export const reportHeading = "text-[22px] font-semibold tracking-tight";
export const caption = "text-[13px] text-muted";
export const note = `${caption} flex items-start gap-2 *:mt-px`;

export function Measurement({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-0.5 py-2">
      <dt className="text-muted">{label}</dt>
      <dd className="font-semibold">{children}</dd>
    </div>
  );
}

export function duration(ms: number) {
  const total = Math.floor(ms / 1000);
  return [Math.floor(total / 3600), Math.floor(total / 60) % 60, total % 60]
    .slice(total >= 3600 ? 0 : 1)
    .map((part) => String(part).padStart(2, "0"))
    .join(":");
}

export function kindLabel(kind: Kind) {
  return kind === "test" ? "Synthetic setup test" : "Simulated play";
}

export function ageLabel(reading: Reading, marked: boolean) {
  const ms = sampleAge(reading);
  if (ms === undefined) return "No sample yet";
  const age = ms < 1000 ? "under 1 s" : Math.floor(ms / 1000) + " s";
  return `Sample ${age} ${marked ? "before mark" : "ago"}`;
}

export function formatRate(value: number) {
  if (value > 0 && value < 0.1) return "<0.1";
  return Number(value.toFixed(1)).toString();
}

export function RecentRates({ reading, example }: { reading: Reading; example: boolean }) {
  const rates = reading.intervals.map(rate);
  const peak = Math.max(1, ...rates.map((value) => value ?? 0));
  const latest = rates.at(-1);
  const hasTrend = rates.length > 1 && rates.some((value) => value !== undefined) && !stale(reading);
  const display = stale(reading)
    ? "Unknown · stale"
    : latest === undefined
      ? "Unknown · missing"
      : formatRate(latest) + (example ? " frames/s" : " updates/s");

  return (
    <div className="ins-rates flex flex-wrap items-center justify-between gap-4 py-4 @max-[521px]:gap-2 @max-[521px]:*:w-full">
      <div>
        <p className={caption}>{example ? "Distinct presentation" : "Local animation"}</p>
        <strong className="block text-lg font-semibold tracking-tight">{display}</strong>
      </div>
      <div className={hasTrend ? undefined : "invisible"}>
        {/* Reserve the tallest bar and label before sample two to keep keyboard focus in view. */}
        <ol
          className="mb-1 flex min-h-[calc(1lh+29px)] contain-inline-size list-none items-end justify-end gap-1 p-0 text-xs text-muted"
          aria-label="Recent rates per second, oldest first"
        >
          {hasTrend &&
            reading.intervals.map((interval, i) => {
              const value = rates[i];
              return (
                <li key={interval.elapsedMs} className="min-w-0 flex-1 text-center">
                  {value === undefined ? (
                    <span aria-label="Missing">—</span>
                  ) : (
                    <span>{formatRate(value)}</span>
                  )}
                  {value !== undefined && (
                    <svg
                      aria-hidden="true"
                      className="mt-[3px] block w-full rounded-t-sm fill-rim forced-colors:border forced-colors:border-[CanvasText]"
                      height={Math.max(2, (26 * value) / peak)}
                    >
                      <rect width="100%" height="100%" />
                    </svg>
                  )}
                </li>
              );
            })}
        </ol>
        <p className={caption}>Recent samples · newest last</p>
      </div>
    </div>
  );
}

const stages = [
  ["source", "Source"],
  ["encode", "Encoded"],
  ["received", "Received"],
  ["decoded", "Decoded"],
  ["presented", "Distinct presentation"],
] as const;

export function Measurements({ reading, example }: { reading: Reading; example: boolean }) {
  const last = reading.intervals.at(-1);
  return (
    <details className="group mb-4.5 border-y border-line forced-colors:border-[ButtonText]">
      <summary className="flex min-h-12 cursor-pointer list-none items-center justify-between gap-2 font-semibold hover:text-accent focus-visible:outline-3 focus-visible:outline-offset-3 focus-visible:outline-focus">
        Video measurements{" "}
        <span className="flex-none group-open:rotate-180">
          <Icon name="down" />
        </span>
      </summary>
      <p className={`${caption} mb-3`}>
        {example
          ? "Scripted frames per second in the latest interval. Only first software presentation markers count."
          : "This local animation has no video stream. Animation updates cannot measure displayed frames."}
      </p>
      <dl className="m-0">
        {stages.map(([key, label]) => {
          const value = last?.[key];
          const display = !example
            ? "Unavailable"
            : stale(reading)
              ? "Unknown · stale"
              : value === undefined
                ? "Unknown · missing"
                : value + " frames/s";
          return (
            <Measurement key={key} label={label}>
              {display}
            </Measurement>
          );
        })}
        <Measurement label="Network timing">Unavailable</Measurement>
        <Measurement label="Packet loss">Unavailable</Measurement>
        <Measurement label="Capture to presentation">Unavailable</Measurement>
      </dl>
      <p className={`${caption} mb-3`}>No calibrated clocks or matched capture and presentation samples.</p>
    </details>
  );
}
