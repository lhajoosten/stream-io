import { useCallback, useEffect, useRef, useState } from "react";
import type { DesktopAction } from "./desktop";
import type { LiveAction } from "./live";

export type ReplayAction = "setup_start" | "setup_status" | "setup_stop" | "setup_clear";
type Action = ReplayAction | LiveAction | DesktopAction;
type HomeAction = "home_status" | "home_manage" | `home_adapter_${number}`;
type Bridge = { invoke(action: Action | HomeAction): Promise<unknown> };
// The pinned Tauri runtime supplies this argument-free bridge. The role
// selects the UI only. Rust enforces the launch mode and allowed actions.
const shell = window as Window & {
  __TAURI_INTERNALS__?: Bridge;
  __SETUP_LIVE__?: unknown;
  __STREAM_HOME__?: unknown;
  __STREAM_DESKTOP__?: unknown;
};
export const bridge = shell.__TAURI_INTERNALS__;
export const liveRole = shell.__SETUP_LIVE__;
export const homeMode = shell.__STREAM_HOME__;
export const desktopMode = homeMode === true && shell.__STREAM_DESKTOP__ === true;

type Protocol<A extends Action, S> = {
  status: A;
  stop: A;
  read: (reply: unknown, action: A) => S;
  lost: S;
  idle: S;
};

export function useSetup<A extends Action, S extends { kind: string }>({
  status,
  stop,
  read,
  lost,
  idle,
}: Protocol<A, S>) {
  const [session, setSession] = useState<S>(idle);
  const pending = useRef<{ action: A } | null>(null);

  // Stop supersedes Start or a poll without waiting for a reply. Ignore
  // stale responses and errors, even after the next attempt has started.
  const request = useCallback(
    async (action: A, immediate?: S) => {
      if (pending.current && (action !== stop || pending.current.action === stop)) return;
      const ticket = { action };
      pending.current = ticket;
      if (immediate) setSession(immediate);
      try {
        if (!bridge) throw new Error();
        const reply = await bridge.invoke(action);
        if (pending.current !== ticket) return;
        const next = read(reply, action);
        setSession(next);
        return next;
      } catch {
        if (pending.current === ticket) setSession(lost);
      } finally {
        if (pending.current === ticket) pending.current = null;
      }
    },
    [stop, read, lost],
  );

  useEffect(() => {
    if (session.kind !== "active") return;
    const timer = window.setTimeout(() => void request(status), 250);
    return () => window.clearTimeout(timer);
  }, [session, request, status]);

  return { session, request };
}
