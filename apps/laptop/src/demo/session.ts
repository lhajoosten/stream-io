export const hosts = [
  { id: "desktop", name: "Windows desktop", available: true },
  { id: "spare", name: "Spare desktop", available: false },
  { id: "living-room", name: "Living room demo PC", available: true },
] as const;

export type Host = (typeof hosts)[number];

type Attempt = {
  kind: "pending";
  host: Host;
  mode: "connect" | "reconnect" | "retry";
  timeout: boolean;
};

export type Session =
  | { kind: "idle"; host: Host; notice?: "canceled" | "switched" }
  | Attempt
  | { kind: "error"; host: Host; reason: "timeout" | "interrupted" | "exhausted" }
  | { kind: "preview"; host: Host; actionsOpen: boolean };

export type DemoEvent =
  | { type: "select"; host: Host }
  | { type: "start"; simulateTimeout?: boolean }
  | { type: "finish"; attempt: Attempt }
  | { type: "stop" }
  | { type: "switch" }
  | { type: "toggleActions" }
  | { type: "interrupt" };

export function transition(session: Session, event: DemoEvent): Session {
  const { host } = session;
  switch (event.type) {
    case "select":
      return session.kind === "idle" ? { kind: "idle", host: event.host } : session;
    case "start": {
      if (session.kind === "pending" || !host.available) return session;
      if (session.kind === "error" && session.reason === "exhausted") return session;
      const mode = session.kind === "idle" ? "connect" : session.kind === "preview" ? "reconnect" : "retry";
      const timeout = session.kind === "error" ? session.reason === "timeout" : !!event.simulateTimeout;
      return { kind: "pending", host, mode, timeout };
    }
    case "finish":
      // A canceled timer can race a new attempt on the very same host.
      if (session !== event.attempt) return session;
      if (session.timeout) {
        return { kind: "error", host, reason: session.mode === "retry" ? "exhausted" : "timeout" };
      }
      return { kind: "preview", host, actionsOpen: false };
    case "stop":
      if (session.kind === "pending") return { kind: "idle", host, notice: "canceled" };
      return session.kind === "preview" ? { kind: "idle", host } : session;
    case "switch":
      return session.kind === "error" || session.kind === "preview"
        ? { kind: "idle", host, notice: "switched" }
        : session;
    case "toggleActions":
      return session.kind === "preview" ? { ...session, actionsOpen: !session.actionsOpen } : session;
    case "interrupt":
      return session.kind === "preview" ? { kind: "error", host, reason: "interrupted" } : session;
  }
}
