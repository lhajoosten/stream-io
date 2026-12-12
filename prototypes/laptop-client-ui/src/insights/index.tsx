import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Icon } from "../Icon";
import { examples, explain, replay, type Example } from "./examples";
import { Session, rate, retentionMs, sampleAge, stale, type Kind, type Reading, type Sample, type Summary } from "./history";
import "./insights.css";

// The player owns sampling and teardown. Opening the panel only starts a
// display clock, so closing it cannot interrupt playback or change sampling.
export function useInsights() {
  const current = useRef<Session | null>(null);
  const [summary, setSummary] = useState<Summary | null>(null);

  const actions = useMemo(() => ({
    start(kind: Kind) {
      current.current = new Session(kind, performance.now());
      setSummary(null);
    },
    record(sample: Sample) {
      current.current?.record(sample, performance.now());
    },
    inspect() {
      return current.current?.inspect(performance.now());
    },
    end(reason: string) {
      if (!current.current) return;
      setSummary(reason === "Cleanup unconfirmed" ? null : current.current.finish(reason, performance.now()));
      current.current = null;
    },
    clear() {
      setSummary(null);
    },
  }), []);

  return { ...actions, summary, hasSummary: summary !== null };
}

export type Insights = ReturnType<typeof useInsights>;

function duration(ms: number) {
  const total = Math.floor(ms / 1000);
  return [Math.floor(total / 3600), Math.floor(total / 60) % 60, total % 60]
    .slice(total >= 3600 ? 0 : 1)
    .map(part => String(part).padStart(2, "0")).join(":");
}

function kindLabel(kind: Kind) {
  return kind === "test" ? "Synthetic setup test" : "Simulated play";
}

function ageLabel(reading: Reading, marked: boolean) {
  const ms = sampleAge(reading);
  if (ms === undefined) return "No sample yet";
  const age = ms < 1000 ? "under 1 s" : Math.floor(ms / 1000) + " s";
  return `Sample ${age} ${marked ? "before mark" : "ago"}`;
}

function formatRate(value: number) {
  if (value > 0 && value < 0.1) return "<0.1";
  return Number(value.toFixed(1)).toString();
}

function RecentRates({ reading, example }: { reading: Reading; example: boolean }) {
  const rates = reading.intervals.map(rate);
  const peak = Math.max(1, ...rates.map(value => value ?? 0));
  const latest = rates.at(-1);
  const display = stale(reading) ? "Unknown · stale" :
    latest === undefined ? "Unknown · missing" : formatRate(latest) + (example ? " frames/s" : " updates/s");

  return (
    <div className="ins-rates">
      <div>
        <p>{example ? "Distinct presentation" : "Local animation"}</p>
        <strong>{display}</strong>
      </div>
      {rates.length > 1 && rates.some(value => value !== undefined) && !stale(reading) && (
        <div>
          <ol aria-label="Recent rates per second, oldest first">
            {rates.map((value, i) => (
              <li key={i}>
                {value === undefined ? <span aria-label="Missing">—</span> : <span>{formatRate(value)}</span>}
                {value !== undefined &&
                  <i aria-hidden="true" style={{ height: Math.max(2, 26 * value / peak) }} />}
              </li>
            ))}
          </ol>
          <p>Recent samples · newest last</p>
        </div>
      )}
    </div>
  );
}

const stages = [
  ["source", "Source"], ["encode", "Encoded"], ["received", "Received"],
  ["decoded", "Decoded"], ["presented", "Distinct presentation"],
] as const;

function Measurements({ reading, example }: { reading: Reading; example: boolean }) {
  const last = reading.intervals.at(-1);
  return (
    <details className="ins-measurements">
      <summary>Video measurements <Icon name="down" /></summary>
      <p>{example
        ? "Scripted frames per second in the latest interval. Only first software presentation markers count."
        : "This local animation has no video stream. Animation updates cannot measure displayed frames."}</p>
      <dl>
        {stages.map(([key, label]) => {
          const value = last?.[key];
          const display = !example ? "Unavailable" : stale(reading) ? "Unknown · stale" :
            value === undefined ? "Unknown · missing" : value + " frames/s";
          return <div key={key}><dt>{label}</dt><dd>{display}</dd></div>;
        })}
        <div><dt>Network timing</dt><dd>Unavailable</dd></div>
        <div><dt>Packet loss</dt><dd>Unavailable</dd></div>
        <div><dt>Capture to presentation</dt><dd>Unavailable</dd></div>
      </dl>
      <p>No calibrated clocks or matched capture and presentation samples.</p>
    </details>
  );
}

export function Diagnostics({ insights, onClose }: { insights: Insights; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [example, setExample] = useState<Example | "">("");
  const [live, setLive] = useState(insights.inspect);
  const [mark, setMark] = useState<Reading>();

  useLayoutEffect(() => {
    const panel = dialog.current!;
    panel.showModal();
    return () => panel.close();
  }, []);

  useEffect(() => {
    const timer = window.setInterval(() => {
      const reading = insights.inspect();
      setLive(reading);
      setMark(previous => {
        if (!reading || !previous) return undefined;
        const oldest = previous.intervals[0]?.elapsedMs ?? previous.elapsedMs;
        return reading.elapsedMs - oldest < retentionMs ? previous : undefined;
      });
    }, 500);
    return () => window.clearInterval(timer);
  }, [insights.inspect]);

  const script = useMemo(() => example ? replay(example) : undefined, [example]);
  const reading = script?.reading ?? mark ?? live;
  const [title, guidance] = reading ? explain(reading, !!script, !!mark) : [];
  return (
    <dialog ref={dialog} className="ins-dialog" aria-labelledby="ins-title"
      onCancel={event => { event.preventDefault(); onClose(); }}>
      <div className="ins-head">
        <h2 id="ins-title">Diagnostics</h2>
        <button type="button" className="ins-close" onClick={onClose} aria-label="Close diagnostics">
          <Icon name="close" />
        </button>
      </div>
      <div className="ins-body">
        <label className="ins-select">
          <span>View</span>
          <select value={example} onChange={event => {
            setExample(event.currentTarget.value as Example | "");
            setMark(undefined);
          }}>
            <option value="">Current session</option>
            <optgroup label="Scripted examples">
              {Object.keys(examples).map(name => <option key={name}>{name}</option>)}
            </optgroup>
          </select>
        </label>
        {reading ? <>
          <div className="ins-context">
            <span>{script ? "Scripted example" : kindLabel(reading.kind)} · Playing</span>
            <span>Health · {script?.health ?? "Unknown"}</span>
          </div>
          <div className="ins-advice">
            <div className="ins-context">
              <span><Icon name="clock" />{mark ? "Marked at " : ""}{duration(reading.elapsedMs)}</span>
              <span>{ageLabel(reading, !!mark)}</span>
            </div>
            <div aria-live="polite">
              <h3>{title}</h3>
              <p>{guidance}</p>
            </div>
          </div>
          <RecentRates reading={reading} example={!!script} />
          <Measurements reading={reading} example={!!script} />
          {script ?
            <p className="ins-note"><Icon name="info" />Example only. These numbers stay separate from your session and its summary.</p> :
            <div className="ins-mark">
              <button type="button" className="action" onClick={() => setMark(mark ? undefined : insights.inspect())}>
                <Icon name={mark ? "play" : "clock"} />{mark ? "Return to now" : "Mark a stutter"}
              </button>
              <p role="status">{mark
                ? `Marked at ${duration(mark.elapsedMs)}. Playback continues.`
                : "Freeze recent counts here. No screen or sound is recorded."}</p>
            </div>
          }
        </> : <p>No active session</p>}
      </div>
    </dialog>
  );
}

export function LastSession({ insights, onBack, onCheck }: { insights: Insights; onBack: () => void; onCheck?: () => void }) {
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => { heading.current?.focus(); }, []);
  const { summary } = insights;
  return (
    <section className="ins-summary" aria-labelledby="ins-last">
      <h1 id="ins-last" tabIndex={-1} ref={heading}>Last session</h1>
      {summary ? <div className="ins-card">
        <div className="ins-end">
          <p>{kindLabel(summary.kind)}</p>
          <h2>{summary.reason}</h2>
        </div>
        <dl>
          <div><dt>Elapsed time</dt><dd>{duration(summary.elapsedMs)}</dd></div>
          <div><dt>Interruptions</dt><dd>{summary.interruptions ?? "Unknown"}</dd></div>
          <div><dt>Actual resolution</dt><dd>Unavailable</dd></div>
          <div><dt>Distinct presentation rate</dt><dd>Unavailable</dd></div>
          <div><dt>Capture-to-presentation latency</dt><dd>Unavailable</dd></div>
        </dl>
        <div className="ins-coverage">
          <p>{summary.observedMs
            ? `Local animation averaged ${formatRate(summary.updates * 1000 / summary.observedMs)} updates/s over ${(summary.observedMs / 1000).toFixed(1)} s of samples.`
            : "No local animation samples."} This preview cannot verify video performance.</p>
          <p>There were no matched video frames or calibrated clocks to measure latency or its uncertainty.</p>
        </div>
      </div> : <p>No recent session</p>}
      <p className="ins-note"><Icon name="info" />Only this summary stays in memory. A new test or play session, reload or exit clears it. Nothing is saved or sent.</p>
      {onCheck && <p>Check your saved PC, then connect again and approve sharing on the gaming PC.</p>}
      <div className="ins-actions">
        {onCheck && <button type="button" className="action" onClick={onCheck}>Check PC</button>}
        <button type="button" className={onCheck ? "action secondary" : "action"} onClick={onBack}>Back to home</button>
        {summary && <button type="button" className="action secondary" onClick={() => {
          insights.clear();
          onBack();
        }}>Clear</button>}
      </div>
    </section>
  );
}
