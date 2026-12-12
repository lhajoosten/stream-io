import { useEffect, useReducer, useRef } from "react";
import { hosts, transition, type Session } from "./session";

const DEMO_CONNECT_MS = 650;
const DEMO_TIMEOUT_MS = 2000;

export function useDemoSession() {
  const [session, send] = useReducer(transition, { kind: "idle", host: hosts[0] });
  const action = useRef<HTMLButtonElement>(null);
  const selectedHost = useRef<HTMLButtonElement>(null);
  const previousKind = useRef<Session["kind"]>("idle");

  useEffect(() => {
    if (session.kind !== "pending") return;
    const timer = window.setTimeout(
      () => send({ type: "finish", attempt: session }),
      session.timeout ? DEMO_TIMEOUT_MS : DEMO_CONNECT_MS,
    );
    return () => window.clearTimeout(timer);
  }, [session]);

  useEffect(() => {
    const previous = previousKind.current;
    if (previous === session.kind) return;
    previousKind.current = session.kind;
    // Removing Cancel leaves focus on the body unless the user moved it.
    if (previous === "pending" && document.activeElement !== document.body) return;
    if (session.kind === "idle" && session.notice === "switched") selectedHost.current?.focus();
    else action.current?.focus();
  }, [session]);

  return { session, send, action, selectedHost };
}
