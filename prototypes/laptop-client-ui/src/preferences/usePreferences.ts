import { useEffect, useState } from "react";

export type Role = "host" | "laptop";

// Only the offline model uses these targets. All three keep the 1080p60
// baseline. They are requests, never measurements or encoder configuration.
export const profiles = {
  Balanced: { mbps: 8, description: "A middle ground for detail and response." },
  "Low Latency": { mbps: 5, description: "Favor response over fine detail by requesting less data." },
  "High Quality": { mbps: 12, description: "Aim for sharper detail with more data and potentially more delay." },
};
export type Quality = keyof typeof profiles;
export const choices = Object.keys(profiles) as Quality[];

export function target(quality: Quality) {
  return `1080p · 60 fps · ${profiles[quality].mbps} Mb/s`;
}

export function supported(quality: Quality, limited: boolean) {
  return !limited || profiles[quality].mbps <= 8;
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
  const { volume, muted } = data as Audio;
  if (!Number.isInteger(volume) || volume < 0 || volume > 100 || typeof muted !== "boolean") {
    return defaultAudio;
  }
  return { volume, muted };
}

function parseRequest(data: unknown): Request {
  const { pairId, quality, working } = data as Request;
  if (!pairId || !Number.isFinite(pairId) || pairId <= 0 || !choices.includes(quality)) return defaultRequest;
  return { pairId, quality, working: working && choices.includes(working) ? working : undefined };
}

export function forgetPlaybackPreferences() {
  try {
    localStorage.removeItem(pairKey);
  } catch {
    // A replacement rehearsal has a different pairId even if removal failed.
  }
}

export function usePreferences(role: Role, pairId?: number) {
  const [audio, setAudio] = useState(() => read(audioKey, defaultAudio, parseAudio));
  const [request, setRequest] = useState(() => read(pairKey, defaultRequest, parseRequest));
  const [limitedPair, setLimitedPair] = useState<number>();
  // The host never inherits or changes the laptop's playback preferences.
  // pairId scopes one offline rehearsal only. It conveys no permission.
  const laptop = role === "laptop";
  const paired = laptop && pairId !== undefined;
  const { volume, muted } = laptop ? audio.data : defaultAudio;
  const active = paired && request.data.pairId === pairId ? request.data : defaultRequest;
  const limited = paired && limitedPair === pairId;

  useEffect(() => {
    if (!paired) {
      setLimitedPair(undefined);
      setRequest({ data: defaultRequest, error: false });
    }
  }, [paired]);

  function choose(quality: Quality) {
    if (paired && supported(quality, limited)) {
      setRequest(write(pairKey, { ...active, pairId, quality }));
    }
  }

  return {
    volume, muted, quality: active.quality, working: active.working, limited,
    storageError: laptop && (audio.error || (paired && request.error)),
    setVolume(value: number) {
      if (laptop && Number.isInteger(value) && value >= 0 && value <= 100) {
        setAudio(write(audioKey, { volume: value, muted }));
      }
    },
    setMuted(value: boolean) {
      if (laptop) setAudio(write(audioKey, { volume, muted: value }));
    },
    setLimited(value: boolean) {
      setLimitedPair(value ? pairId : undefined);
    },
    choose,
    saveWorking() {
      if (paired && supported(active.quality, limited)) {
        setRequest(write(pairKey, { pairId, quality: active.quality, working: active.quality }));
      }
    },
    reset() {
      if (laptop) setAudio(write(audioKey, defaultAudio));
      if (paired) setRequest(write(pairKey, { pairId, ...defaultRequest }));
    },
  };
}

export type Preferences = ReturnType<typeof usePreferences>;
