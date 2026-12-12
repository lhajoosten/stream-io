// Fixed numeric schema for the local preview and the separate scripted examples.
// Each interval counts new events since the previous sample, never cumulative totals.
export type Kind = "play" | "test";
export type Sample = {
  elapsedMs: number;
  source?: number;
  encode?: number;
  received?: number;
  decoded?: number;
  presented?: number;
};

export const retentionMs = 600_000;

const normal = ["Test complete", "Test cancelled", "Disconnected", "PC forgotten"];
const interrupted = [
  "Host unavailable",
  "Software fallback",
  "Presentation stalled",
  "Access revoked",
  "Display unavailable",
  "Connection timed out",
  "Connection lost",
  "Host stopped sharing",
];

export type Summary = {
  kind: Kind;
  elapsedMs: number;
  reason: string;
  interruptions?: number;
  updates: number;
  observedMs: number;
};

export type Interval = Sample & { durationMs: number };
export type Reading = {
  kind: Kind;
  elapsedMs: number;
  intervals: readonly Interval[];
};

function count(value?: number) {
  return value !== undefined && Number.isSafeInteger(value) && value >= 0 && value <= 1_000_000
    ? value
    : undefined;
}

// Only the last five intervals can be inspected. One extra frozen reading may
// be held by the player for a mark. A mark never copies the session or summary.
export class Session {
  private intervals: Interval[] = [];
  private updates = 0;
  private observedMs = 0;
  private lastMs = 0;

  constructor(
    private readonly kind: Kind,
    private readonly startMs: number,
  ) {}

  record(sample: Sample, now: number, clock: "session" | "scene" = "session") {
    const { elapsedMs } = sample;
    if (!Number.isFinite(elapsedMs) || elapsedMs <= this.lastMs || elapsedMs > now - this.startMs) return;

    // Scene reports are synchronous. Timestamp them on the session timeline,
    // but measure coverage only between ticks of the scene's own clock.
    const interval: Interval = {
      elapsedMs: clock === "scene" ? now - this.startMs : elapsedMs,
      durationMs: elapsedMs - this.lastMs,
      source: count(sample.source),
      encode: count(sample.encode),
      received: count(sample.received),
      decoded: count(sample.decoded),
      presented: count(sample.presented),
    };
    this.lastMs = elapsedMs;
    this.intervals = [...this.recent(now).slice(-4), interval];
    if (interval.presented !== undefined) {
      this.updates += interval.presented;
      this.observedMs += interval.durationMs;
    }
  }

  private recent(now: number) {
    return this.intervals.filter((sample) => now - this.startMs - sample.elapsedMs < retentionMs);
  }

  inspect(now: number): Reading {
    return { kind: this.kind, elapsedMs: now - this.startMs, intervals: this.recent(now) };
  }

  finish(reason: string, now: number): Summary {
    // Every simulated interruption ends the attempt. A retry is a new session.
    const known = normal.includes(reason) || interrupted.includes(reason);
    return {
      kind: this.kind,
      elapsedMs: now - this.startMs,
      reason: known ? reason : "Session ended",
      interruptions: known ? Number(interrupted.includes(reason)) : undefined,
      updates: this.updates,
      observedMs: this.observedMs,
    };
  }
}

export function sampleAge({ elapsedMs, intervals }: Reading) {
  const last = intervals.at(-1);
  return last && elapsedMs - last.elapsedMs;
}

export function stale(reading: Reading) {
  return (sampleAge(reading) ?? 0) > 3000;
}

export function rate(interval?: Interval) {
  if (interval?.presented === undefined) return undefined;
  return (interval.presented * 1000) / interval.durationMs;
}
