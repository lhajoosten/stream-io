import { useCallback, useState } from "react";
import { useSetup } from "./bridge";
import {
  desktopStart,
  effectiveMbps,
  profiles,
  readDesktop,
  supports1440,
  type Bitrate,
  type DesktopAction,
  type DesktopSession,
  type Duration,
  type Profile,
  type Source,
} from "./desktop";
import type { Role } from "./live";
const idle = { kind: "idle" } as const;
const lost = { kind: "unknown" } as const;
const active = { kind: "active", stopping: false } as const;
export function useDesktopSession(role: Role, collect: boolean, changing: boolean) {
  const host = role === "host";
  const [duration, setDuration] = useState<Duration>("1m");
  const [source, setSource] = useState<Source>();
  const [syncing, setSyncing] = useState(false);
  const [profile, setProfile] = useState<Profile>("1080p");
  const [bitrate, setBitrate] = useState<Bitrate>("default");
  const { label, fps } = profiles[profile];
  const mbps = effectiveMbps(profile, bitrate);
  const experimental = profile !== "1080p" || bitrate !== "default";
  const start = desktopStart({
    role,
    source,
    profile,
    duration,
    bitrate,
    collect,
  });
  const listing = host && !source && !syncing;
  const read = useCallback(
    (reply: unknown, action: DesktopAction) =>
      readDesktop(reply, {
        action,
        role,
        duration,
        listing: (listing && action !== "desktop_sync") || action === "desktop_list",
        profile,
      }),
    [role, duration, listing, profile],
  );
  const { session, request } = useSetup<DesktopAction, DesktopSession>({
    status: "desktop_status",
    stop: "desktop_stop",
    read,
    lost,
    idle,
  });
  const displays = session.kind === "listed" ? session.displays : undefined;
  const stopping = session.kind === "active" && session.stopping;
  function findDisplays() {
    setSource(undefined);
    void request("desktop_list", active);
  }

  const canStart = !!start && !changing;
  function begin(detail: number) {
    if (detail <= 1 && canStart && start) void request(start, active);
  }
  function syncReports() {
    setSyncing(true);
    void request("desktop_sync", active);
  }
  function checkStatus() {
    void request("desktop_status");
  }
  function stop() {
    void request("desktop_stop", { kind: "active", stopping: true });
  }

  return {
    display: { displays, source, select: setSource, find: findDisplays },
    options: {
      profile,
      bitrate,
      duration,
      highResolution: supports1440(role, source),
      changeProfile: setProfile,
      changeBitrate: setBitrate,
      changeDuration: setDuration,
    },
    summary: { label, fps, mbps, experimental },
    status: { session, syncing, listing, stopping, checkStatus, stop },
    commands: { canStart, begin, syncReports },
  };
}
