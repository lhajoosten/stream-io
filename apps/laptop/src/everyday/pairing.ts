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

// Keep the last observed storage value separate from the in-memory rehearsal.
// Even after a failed write, a retry must not remove a replacement in another tab.
type Stored = string | null | undefined;
type Snapshot = {
  stored: Stored;
  pair: Bookmark | null;
  issue: "blocked" | "invalid" | "stale" | "incomplete" | null;
};

const empty = "null";

function readStored(): Stored {
  try {
    return localStorage.getItem(key);
  } catch {
    return undefined;
  }
}

function read(stored: Stored): Snapshot {
  if (stored === undefined) return { stored, issue: "blocked", pair: null };
  if (stored === null || stored === empty) return { stored, issue: null, pair: null };
  try {
    const data: Bookmark = JSON.parse(stored);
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
      return { stored, issue: null, pair: data };
    }
  } catch {
    // Invalid local bookmarks start at the empty state.
  }
  return { stored, issue: "invalid", pair: null };
}

function clearStored(expected: Stored): Snapshot {
  const failed: Snapshot = { stored: expected, pair: null, issue: "incomplete" };
  let stored = readStored();
  if (stored === null || stored === empty) return read(stored);
  if (stored === undefined || stored !== expected) return failed;
  try {
    localStorage.removeItem(key);
  } catch {
    // Deletion can fail even when replacement is available.
  }
  stored = readStored();
  if (stored === expected) {
    try {
      localStorage.setItem(key, empty);
    } catch {
      // Only a verified empty value counts as removal.
    }
    stored = readStored();
  }
  return stored === null || stored === empty ? read(stored) : failed;
}

export function useBookmark() {
  const [snapshot, setSnapshot] = useState(() => read(readStored()));

  function clear(forgetQuality?: (attempt: number) => boolean) {
    const result = clearStored(snapshot.stored);
    const previous = snapshot.pair;
    if (result.issue || (previous && forgetQuality?.(previous.attempt) === false)) {
      setSnapshot({
        stored: result.stored,
        issue: "incomplete",
        pair: previous && { ...previous, step: "removing" },
      });
      return false;
    }
    setSnapshot(result);
    return true;
  }

  function save(pair: Bookmark) {
    const value = JSON.stringify(pair);
    try {
      if (snapshot.stored !== undefined && readStored() === snapshot.stored) localStorage.setItem(key, value);
    } catch {
      // Check the result below, including writes that silently did nothing.
    }
    if (readStored() === value) {
      setSnapshot({ stored: value, pair, issue: null });
      return;
    }
    // Fence a stale bookmark even when writing a pending removal failed.
    const result = clearStored(snapshot.stored);
    const issue = result.issue === null ? "blocked" : pair.step === "removing" ? "incomplete" : "stale";
    setSnapshot({ stored: result.stored, pair, issue });
  }

  function current(removal = false) {
    const stored = readStored();
    if (stored === snapshot.stored) return true;
    // Keep the intended target for retry. An unreadable key cannot be cleared.
    if (stored === undefined && (removal || snapshot.issue === "incomplete")) return true;
    setSnapshot(read(stored));
    return false;
  }
  return { pair: snapshot.pair, issue: snapshot.issue, save, clear, current };
}
