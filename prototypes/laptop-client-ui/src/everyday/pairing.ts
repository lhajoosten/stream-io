import { useState } from "react";

// A bookmark in a local walkthrough. Never use these values to authorize a
// device, locate a peer, generate credentials, or restore a session.
export const laptopNames = ["Laptop", "Travel laptop", "Sofa laptop"] as const;
export const pcNames = ["Gaming PC", "Studio PC", "Den PC"] as const;
export type Names = { pc: (typeof pcNames)[number]; laptop: (typeof laptopNames)[number] };
export const defaults: Names = { pc: pcNames[0], laptop: laptopNames[0] };
export type Step = "laptop" | "host" | "checkPC" | "checkLaptop";
export type Bookmark = Names & {
  step: Step | "paired" | "changed" | "removing";
  endpoint: "A" | "B";
  started: number;
  // Distinguish playback choices even when two rehearsals have the same timestamp.
  attempt: number;
};
export const key = "stream-io.rehearsal.v1";
export const lifetime = 120_000;
export const expired = (pair: Bookmark) =>
  (pair.step === "checkPC" || pair.step === "checkLaptop") &&
  (Date.now() < pair.started || Date.now() >= pair.started + lifetime);

type Snapshot = { pair: Bookmark | null; issue: "blocked" | "invalid" | "stale" | null };

function read(): Snapshot {
  let raw;
  try {
    raw = localStorage.getItem(key);
  } catch {
    return { issue: "blocked", pair: null };
  }
  if (raw === null) return { issue: null, pair: null };
  try {
    const data: Bookmark = JSON.parse(raw);
    if (
      data &&
      Object.keys(data).length === 6 &&
      (data.endpoint === "A" || data.endpoint === "B") &&
      ["laptop", "host", "checkPC", "checkLaptop", "paired", "changed", "removing"].includes(data.step) &&
      pcNames.includes(data.pc) &&
      laptopNames.includes(data.laptop) &&
      Number.isSafeInteger(data.attempt) &&
      data.attempt > 0 &&
      Number.isSafeInteger(data.started) &&
      data.started > 0
    ) {
      return { issue: null, pair: data };
    }
  } catch {
    // Invalid local bookmarks start at the empty state.
  }
  return { issue: "invalid", pair: null };
}

export function useBookmark() {
  const [snapshot, setSnapshot] = useState(read);
  function save(pair: Bookmark | null) {
    try {
      if (pair) localStorage.setItem(key, JSON.stringify(pair));
      else localStorage.removeItem(key);
      setSnapshot({ pair, issue: null });
    } catch {
      // Keep playing through the tutorial with in-memory props. Do not
      // report durable removal if even storage removal is unavailable.
      let issue: "blocked" | "stale" = "blocked";
      try {
        localStorage.removeItem(key);
      } catch {
        issue = "stale";
      }
      setSnapshot({ pair, issue });
    }
  }

  function current() {
    if (snapshot.issue) return true;
    const latest = read();
    const saved = latest.pair;
    const expected = snapshot.pair;
    if (
      latest.issue ||
      saved?.attempt !== expected?.attempt ||
      saved?.step !== expected?.step ||
      saved?.started !== expected?.started ||
      saved?.endpoint !== expected?.endpoint ||
      saved?.pc !== expected?.pc ||
      saved?.laptop !== expected?.laptop
    ) {
      setSnapshot(latest);
      return false;
    }
    return true;
  }
  return { ...snapshot, save, current };
}
