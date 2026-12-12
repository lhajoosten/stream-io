import { useState } from "react";

export type Role = "host" | "laptop";

// Only the offline model uses these targets. All three keep the 1080p60
// baseline. They are requests, never measurements or encoder configuration.
export const profiles = {
  Balanced: { mbps: 8, description: "A middle ground for detail and response." },
  "Low Latency": { mbps: 5, description: "Favor response over fine detail by requesting less data." },
  "High Quality": {
    mbps: 12,
    description: "Aim for sharper detail with more data and potentially more delay.",
  },
};
export type Quality = keyof typeof profiles;
export const choices = Object.keys(profiles) as Quality[];

export function target(quality: Quality) {
  return `1080p · 60 fps · ${profiles[quality].mbps} Mb/s`;
}

export function supported(quality: Quality, limited: boolean) {
  return !limited || profiles[quality].mbps <= 8;
}

// Reset can change the next request while the mounted player keeps its original one.
export function canSaveWorking(current: Quality, next: Quality, limited: boolean) {
  return current === next && supported(current, limited);
}

const audioKey = "stream-io.laptop.audio.v1";
const pairKey = "stream-io.laptop.quality.v1";
const defaultAudio = { volume: 70, muted: true };
type Audio = typeof defaultAudio;
type Request = { pairId?: number; quality: Quality; working?: Quality };
const defaultRequest: Request = { quality: "Balanced" };

function read<T>(key: string, initial: T, parse: (data: unknown) => T) {
  try {
    const raw = localStorage.getItem(key);
    return { data: raw === null ? initial : parse(JSON.parse(raw)), error: false };
  } catch {
    return { data: initial, error: true };
  }
}

function write<T>(key: string, data: T) {
  try {
    localStorage.setItem(key, JSON.stringify(data));
    return { data, error: false };
  } catch {
    return { data, error: true };
  }
}

function parseAudio(data: unknown): Audio {
  if (!data || typeof data !== "object" || !("volume" in data) || !("muted" in data)) return defaultAudio;
  const { volume, muted } = data;
  if (
    typeof volume !== "number" ||
    !Number.isInteger(volume) ||
    volume < 0 ||
    volume > 100 ||
    typeof muted !== "boolean"
  ) {
    return defaultAudio;
  }
  return { volume, muted };
}

function isQuality(value: unknown): value is Quality {
  return typeof value === "string" && Object.hasOwn(profiles, value);
}

function parseRequest(data: unknown): Request {
  if (!data || typeof data !== "object" || !("pairId" in data) || !("quality" in data)) return defaultRequest;
  const { pairId, quality } = data;
  if (typeof pairId !== "number" || !Number.isFinite(pairId) || pairId <= 0 || !isQuality(quality))
    return defaultRequest;
  const working = "working" in data && isQuality(data.working) ? data.working : undefined;
  return { pairId, quality, working };
}

// A changed preset can still belong to this attempt, even if its quality
// is no longer recognized. Only an empty key or another owner confirms removal.
function playbackCleared(attempt: number) {
  const saved = localStorage.getItem(pairKey);
  if (saved === null) return true;
  let data: unknown;
  try {
    data = JSON.parse(saved);
  } catch {
    return false;
  }
  if (data === null) return true;
  if (typeof data !== "object" || !("pairId" in data)) return false;
  const { pairId } = data;
  return typeof pairId === "number" && Number.isSafeInteger(pairId) && pairId > 0 && pairId !== attempt;
}

export function forgetPlaybackPreferences(attempt: number) {
  try {
    if (playbackCleared(attempt)) return true;
    try {
      localStorage.removeItem(pairKey);
    } catch {
      // Deletion and replacement can fail independently.
    }
    if (playbackCleared(attempt)) return true;
    localStorage.setItem(pairKey, "null");
    return playbackCleared(attempt);
  } catch {
    return false;
  }
}

export function usePreferences(role: Role, pairId?: number) {
  // Every new rehearsal gets a new attempt ID. Scope both the request and its
  // storage warning to that ID, so a replacement pair starts at the defaults.
  const laptop = role === "laptop";
  const paired = laptop && pairId !== undefined;
  const [audio, setAudio] = useState(() =>
    laptop ? read(audioKey, defaultAudio, parseAudio) : { data: defaultAudio, error: false },
  );
  const [request, setRequest] = useState(() => ({
    attempt: pairId,
    ...(paired ? read(pairKey, defaultRequest, parseRequest) : { data: defaultRequest, error: false }),
  }));
  const [limitedPair, setLimitedPair] = useState<number>();
  const { volume, muted } = laptop ? audio.data : defaultAudio;
  const current = paired && request.attempt === pairId;
  const active = current && request.data.pairId === pairId ? request.data : defaultRequest;
  const limited = paired && limitedPair === pairId;

  function save(next: Request) {
    if (paired) setRequest({ attempt: pairId, ...write(pairKey, { ...next, pairId }) });
  }

  function choose(quality: Quality) {
    if (paired && supported(quality, limited)) {
      save({ ...active, quality });
    }
  }

  return {
    volume,
    muted,
    quality: active.quality,
    working: active.working,
    limited,
    storageError: laptop && (audio.error || (current && request.error)),
    setVolume(value: number) {
      if (laptop && Number.isInteger(value) && value >= 0 && value <= 100) {
        setAudio(write(audioKey, { volume: value, muted }));
      }
    },
    setMuted(value: boolean) {
      if (laptop) setAudio(write(audioKey, { volume, muted: value }));
    },
    setLimited(value: boolean) {
      if (paired) setLimitedPair(value ? pairId : undefined);
    },
    choose,
    saveWorking(current: Quality) {
      if (paired && canSaveWorking(current, active.quality, limited)) {
        save({ quality: current, working: current });
      }
    },
    reset() {
      if (laptop) setAudio(write(audioKey, defaultAudio));
      save(defaultRequest);
    },
  };
}

export type Preferences = ReturnType<typeof usePreferences>;
