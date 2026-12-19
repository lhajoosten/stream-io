import { useCallback, useState } from "react";
import { useSetup } from "./bridge";
import { readDesktop, supports1440, type DesktopAction, type DesktopSession, type Source } from "./desktop";
import type { Role } from "./live";
const active = { kind: "active", stopping: false } as const;
const idle = { kind: "idle" } as const;
const lost = { kind: "unknown" } as const;
type SeriesResult = Extract<DesktopSession, { kind: "ended" }>["result"];

function seriesEligibility(role: Role, source: Source | undefined, result: SeriesResult | undefined) {
  const blocked =
    result?.reason === "cleanup" || result?.reason === "busy" || result?.reason === "unavailable";
  return {
    blocked,
    canAllow: role === "host" && !blocked && !!source && supports1440(role, source),
    canRun: role !== "host" && !blocked,
  };
}

export function useTestSeriesSession(role: Role) {
  const host = role === "host";
  const [source, select] = useState<Source>();
  const [rate, setRate] = useState<60 | 120>(60);
  const listing = host && !source;
  const read = useCallback(
    (reply: unknown, action: DesktopAction) =>
      readDesktop(reply, {
        action,
        role,
        duration: "trial",
        listing,
        profile: "1440p120",
      }),
    [role, listing],
  );
  const { session, request } = useSetup<DesktopAction, DesktopSession>({
    status: "desktop_status",
    stop: "desktop_stop",
    read,
    lost,
    idle,
  });
  const result = session.kind === "ended" ? session.result : undefined;
  const unknown = session.kind === "unknown";
  const stopping = session.kind === "active" && session.stopping;
  const settings = `1440p · 120 fps · ${rate} Mbps · 15 seconds`;
  const { blocked, canAllow, canRun } = seriesEligibility(role, source, result);
  function start(next: 60 | 120) {
    if (!canRun) return;
    setRate(next);
    void request(next === 60 ? "desktop_test_60" : "desktop_test_120", active);
  }
  function findDisplays() {
    select(undefined);
    void request("desktop_list", active);
  }
  function allow() {
    if (canAllow && source) void request(`desktop_allow_${source.index}`, active);
  }
  function checkStatus() {
    void request("desktop_status");
  }
  function stop() {
    void request("desktop_stop", { kind: "active", stopping: true });
  }
  return {
    display: {
      displays: session.kind === "listed" ? session.displays : undefined,
      source,
      select,
      find: findDisplays,
    },
    run: { rate, settings, start, canAllow, canRun, allow },
    status: { session, unknown, stopping, listing, blocked, checkStatus, stop },
  };
}
