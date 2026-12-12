import { Icon } from "../Icon";
import { sampleAge, rate, stale, type Kind, type Reading } from "./history";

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
    <div className="ins-rates flex flex-wrap items-center justify-between gap-4 py-4">
      <div>
        <p>{example ? "Distinct presentation" : "Local animation"}</p>
        <strong>{display}</strong>
      </div>
      <div className={hasTrend ? undefined : "invisible"}>
        <ol className="flex items-end justify-end gap-1" aria-label="Recent rates per second, oldest first">
          {hasTrend &&
            reading.intervals.map((interval, i) => {
              const value = rates[i];
              return (
                <li key={interval.elapsedMs} className="flex-1 text-center">
                  {value === undefined ? (
                    <span aria-label="Missing">—</span>
                  ) : (
                    <span>{formatRate(value)}</span>
                  )}
                  {value !== undefined && (
                    <i aria-hidden="true" style={{ height: Math.max(2, (26 * value) / peak) }} />
                  )}
                </li>
              );
            })}
        </ol>
        <p>Recent samples · newest last</p>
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
    <details className="ins-measurements">
      <summary className="flex items-center justify-between gap-2">
        Video measurements <Icon name="down" />
      </summary>
      <p>
        {example
          ? "Scripted frames per second in the latest interval. Only first software presentation markers count."
          : "This local animation has no video stream. Animation updates cannot measure displayed frames."}
      </p>
      <dl>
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
            <div key={key}>
              <dt>{label}</dt>
              <dd>{display}</dd>
            </div>
          );
        })}
        <div>
          <dt>Network timing</dt>
          <dd>Unavailable</dd>
        </div>
        <div>
          <dt>Packet loss</dt>
          <dd>Unavailable</dd>
        </div>
        <div>
          <dt>Capture to presentation</dt>
          <dd>Unavailable</dd>
        </div>
      </dl>
      <p>No calibrated clocks or matched capture and presentation samples.</p>
    </details>
  );
}
