import { useCallback, useEffect, useRef, useState } from "react";
import type { DesktopAction } from "./desktop";
import type { LiveAction } from "./live";

export type ReplayAction = "setup_start" | "setup_status" | "setup_stop" | "setup_clear";
type Action = ReplayAction | LiveAction | DesktopAction;
type HomeAction =
  | "desktop_host_export"
  | "desktop_export"
  | "home_status"
  | "home_manage"
  | `home_adapter_${number}`;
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

type Pending<A> = { action: A; timer?: number };
const replyTimeoutMs = 5_000;

function canStartRequest<A>(pending: Pending<A> | null, action: A, stop: A): boolean {
  return !pending || (action === stop && pending.action !== stop);
}

// Bound stop acknowledgements and polls, never the native session itself.
function withReplyDeadline<A>(response: Promise<unknown>, ticket: Pending<A>): Promise<unknown> {
  const deadline = new Promise<never>((_, reject) => {
    ticket.timer = window.setTimeout(() => reject(new Error()), replyTimeoutMs);
  });
  return Promise.race([response, deadline]);
}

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
  const pending = useRef<Pending<A> | null>(null);

  const clearPending = useCallback(() => {
    window.clearTimeout(pending.current?.timer);
    pending.current = null;
  }, []);
  useEffect(() => clearPending, [clearPending]);

  // Stop supersedes Start or a poll without waiting for a reply. Ignore
  // stale responses and errors, even after the next attempt has started.
  const request = useCallback(
    async (action: A, immediate?: S) => {
      if (!canStartRequest(pending.current, action, stop)) return;
      if (pending.current) clearPending();
      const ticket: Pending<A> = { action };
      pending.current = ticket;
      if (immediate) setSession(immediate);
      try {
        if (!bridge) throw new Error();
        let response = bridge.invoke(action);
        if (action === stop || action === status) response = withReplyDeadline(response, ticket);
        const reply = await response;
        if (pending.current !== ticket) return;
        const next = read(reply, action);
        setSession(next);
        return next;
      } catch {
        if (pending.current === ticket) setSession(lost);
        return;
      } finally {
        if (pending.current === ticket) clearPending();
      }
    },
    [stop, status, read, lost, clearPending],
  );

  useEffect(() => {
    if (session.kind !== "active" || pending.current) return;
    const timer = window.setTimeout(() => void request(status), 250);
    return () => window.clearTimeout(timer);
  }, [session, request, status]);

  return { session, request };
}
