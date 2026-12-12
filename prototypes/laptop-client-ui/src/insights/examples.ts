import { Session, stale, type Reading, type Sample } from "./history";

const clean = { source: 10, encode: 10, received: 10, decoded: 10, presented: 10 };
const idle = { source: 0, encode: 0, received: 0, decoded: 0, presented: 0 };

// Scripted seconds for a separate continuous 10 Hz fixture. Selecting an
// example cannot inject measurements into the current session.
export const examples = {
  "Steady playback": clean,
  "Idle source": idle,
  "Slow encoding": { ...clean, encode: 4, received: 4, decoded: 4, presented: 4 },
  "Slow delivery": { ...clean, received: 4, decoded: 4, presented: 4 },
  "Slow decoding": { ...clean, decoded: 4, presented: 4 },
  "Presentation stall": { ...clean, presented: 0 },
  "Overlapping symptoms": { ...clean, decoded: 4, presented: 0 },
  "Missing measurements": {},
  "Stale measurements": clean,
  "Recovered playback": { ...clean, presented: 0 },
} satisfies Record<string, Omit<Sample, "elapsedMs">>;

export type Example = keyof typeof examples;
type Health = "Unknown" | "Stable" | "Unstable";

// Offline policy from docs/spec/002-local-diagnostics.md. Never grade an
// intentionally idle source or apply this threshold to the local animation.
export function fixtureHealth(samples: Sample[]): Health {
  let health: Health = "Unknown";
  let passing = 0;
  let failing = 0;
  let recent: number[] = [];
  let previous = 0;
  for (const { elapsedMs, presented } of samples) {
    if (elapsedMs - previous !== 1000 || presented === undefined) {
      recent = [];
      passing = failing = 0;
      health = "Unknown";
    }
    previous = elapsedMs;
    if (presented === undefined) continue;
    recent = [...recent.slice(-4), presented];
    if (recent.length < 5) continue;
    if (recent.reduce((a, b) => a + b) < 50) {
      passing = 0;
      if (++failing >= 2) health = "Unstable";
    } else {
      failing = 0;
      if (++passing >= 3 || health === "Unknown") health = "Stable";
    }
  }
  return health;
}

export function replay(name: Example) {
  const session = new Session("test", 0);
  const samples = Array.from({ length: name === "Recovered playback" ? 17 : 10 }, (_, i) => ({
    ...(i < 5 || i >= 10 ? clean : examples[name]),
    elapsedMs: (i + 1) * 1000,
  }));
  for (const sample of samples) session.record(sample, sample.elapsedMs);
  const reading = session.inspect(samples.length * 1000 + (name === "Stale measurements" ? 4000 : 0));
  const health = name === "Idle source" || stale(reading) ? "Unknown" : fixtureHealth(samples);
  return { reading, health };
}

export function explain(reading: Reading, example: boolean, marked: boolean) {
  const last = reading.intervals.at(-1);
  if (stale(reading)) {
    return [
      "Measurements are stale",
      "Wait for a new sample before checking again. The last reading is over three seconds old.",
    ];
  }
  if (!example || !last) {
    if (marked || last?.presented === undefined) {
      return [
        "Insufficient data",
        "This preview cannot locate a video stutter. Try a setup test when a real connection is available.",
      ];
    }
    if (last.presented === 0) {
      return [
        "No animation updates",
        "Check whether motion is paused or reduced. A still preview alone cannot explain a video stall.",
      ];
    }
    return [
      "The local preview is updating",
      "Video health is unknown. Use a setup test on a connected laptop to check playback.",
    ];
  }

  const { source, encode, received, decoded, presented } = last;
  if (
    source === undefined ||
    encode === undefined ||
    received === undefined ||
    decoded === undefined ||
    presented === undefined
  ) {
    return ["Insufficient data", "Some counts are missing. Check again when all stages are reporting."];
  }
  if (source === 0) {
    return ["No new frames at the source", "The game may be idle. Check again while something is moving."];
  }

  // Compare only adjacent stages over the same interval. A lower count
  // describes a symptom; it does not identify a cause or measure packet loss.
  const symptoms = [
    encode < source && [
      "Encoding fell behind",
      "The PC encoded fewer frames than it produced. Try a lighter quality profile.",
    ],
    received < encode && [
      "Fewer frames arrived",
      "The laptop received fewer frames than the PC encoded. Check the connection on both devices. Packet loss is unknown.",
    ],
    decoded < received && [
      "Decoding fell behind",
      "The laptop decoded fewer frames than it received. Try closing other video apps.",
    ],
    presented < decoded && [
      presented === 0 ? "Presentation stalled" : "Presentation fell behind",
      "The laptop showed fewer new frames than it decoded. Check whether playback is paused.",
    ],
  ].filter(Boolean);
  if (symptoms.length > 1) {
    return [
      "Several stages slowed down",
      "The cause is unclear. Run the setup test again to see which stages recover.",
    ];
  }
  return (
    symptoms[0] || [
      "Playback looks steady",
      "The frame counts match. If it feels uneven, repeat the test during motion.",
    ]
  );
}
