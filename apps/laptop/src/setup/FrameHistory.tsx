import type { History, Result } from "./desktop";
import type { Role } from "./live";
import { Note } from "./Controls";

type Event = History["events"][number];

function describe(row: Event) {
  const duration = row.durationUs === null ? "" : ` · ${row.durationUs} µs`;
  return `Tick ${row.tick} · ${row.label}${duration}`;
}

function observations(history: History, role: Role) {
  const { events, maxima, waits, waitedUs, superseded, hidden, other, peak, skipped } = history;
  const native =
    waits + waitedUs + superseded + hidden + other + skipped > 0 ||
    [...maxima, ...events].some(({ code }) => code < 11 || code > 17);
  if (role === "host") {
    return [
      `Observed peak outstanding pictures: ${peak || "unavailable"}`,
      native ? `Observed skips before submissions: ${skipped}` : "Capture markers unavailable",
    ];
  }
  return native
    ? [
        `Observed waiting screen: ${waits} starts · ${(waitedUs / 1000).toFixed(3)} ms in completed waits`,
        `Observed withheld paints: ${superseded} superseded · ${hidden} hidden · ${other} other`,
      ]
    : ["Player markers unavailable"];
}

export function FrameHistory({
  history,
  result,
  role,
  settings,
}: {
  history: History;
  result: Result;
  role: Role;
  settings: string;
}) {
  const { events, maxima, total, captureGap, spanUs, cadence } = history;
  const last = events.at(-1);
  const summary = [
    last ? `Last observed: ${describe(last)}` : "No local frame events available",
    `${events.length} of ${total} observed events retained · ${total - events.length} evicted`,
    ...observations(history, role),
  ];
  if (role === "laptop" && result.reason === "complete") {
    summary.push(
      cadence === null
        ? "First capture paint rate unavailable"
        : `First capture paints: ${cadence.toFixed(2)}/s over ${spanUs} µs`,
    );
    if (captureGap)
      summary.push(
        `First paint gaps: ${captureGap.samples} samples · p95 ${captureGap.p95Us} µs · p99 ${captureGap.p99Us} µs · max ${captureGap.maxUs} µs at tick ${captureGap.worstTick}`,
      );
  }
  const limits =
    "Best effort only. Missing events and zero counts cannot rule out losses. Local GDI paints do not establish display timing or cross-device latency.";
  const text = [
    `Stream I/O · ${role} · ${settings} · ${result.reason}`,
    ...summary,
    limits,
    "Helper events may arrive late. Compare ticks across devices.",
    "Session summary (durations in µs unless labelled)",
    JSON.stringify(result),
    "Observed maxima across this attempt",
    ...maxima.map(describe),
    "Recent events in local receipt order (oldest first)",
    ...events.map(describe),
  ].join("\n");
  return (
    <details className="min-w-0 rounded-2xl border border-slate-300 px-4 text-sm leading-6 tabular-nums dark:border-slate-700">
      <summary className="cursor-pointer py-3 font-semibold text-teal-700 focus-visible:outline-2 dark:text-teal-300">
        Local frame history
      </summary>
      <div className="space-y-2 pb-3">
        {summary.map((line) => (
          <p key={line}>{line}</p>
        ))}
        <Note>{limits} Helper events may arrive late. Compare ticks across devices.</Note>
        {maxima.length > 0 && (
          <section>
            <h3 className="font-semibold">Observed maxima across this attempt</h3>
            <ul>
              {maxima.map((row) => (
                <li key={row.code}>{describe(row)}</li>
              ))}
            </ul>
          </section>
        )}
        <label className="block font-semibold" htmlFor="frame-report">
          Comparison report
        </label>
        <p>
          Focus the report, press Ctrl+A, then Ctrl+C to copy. Includes the session summary and recent events
          in local receipt order.
        </p>
        <textarea
          id="frame-report"
          className="block w-full rounded-lg border border-slate-400 bg-transparent p-2 font-mono text-xs leading-5 focus-visible:outline-2"
          rows={10}
          value={text}
          readOnly
          spellCheck={false}
        />
      </div>
    </details>
  );
}
