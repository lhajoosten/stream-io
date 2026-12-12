import { describe, expect, it } from "vitest";
import { hosts, transition, type Session } from "../src/demo/session";

const idle: Session = { kind: "idle", host: hosts[0] };

function start(session: Session, simulateTimeout = false) {
  const attempt = transition(session, { type: "start", simulateTimeout });
  if (attempt.kind !== "pending") throw new Error("Expected a pending demo");
  return attempt;
}

describe("offline demo connection", () => {
  it("allows selection but prevents starting on an offline host", () => {
    const offline = transition(idle, { type: "select", host: hosts[1] });
    expect(transition(offline, { type: "start" })).toBe(offline);
  });

  it("rejects overlapping starts and host changes while connecting", () => {
    const pending = start(idle);
    expect(transition(pending, { type: "start" })).toBe(pending);
    expect(transition(pending, { type: "select", host: hosts[2] })).toBe(pending);
  });

  it("ignores an obsolete completion even after restarting the same host", () => {
    const first = start(idle);
    const canceled = transition(first, { type: "stop" });
    expect(transition(canceled, { type: "finish", attempt: first })).toBe(canceled);
    const second = start(canceled);
    expect(transition(second, { type: "finish", attempt: first })).toBe(second);
    expect(transition(second, { type: "finish", attempt: second })).toEqual({
      kind: "preview",
      host: idle.host,
      actionsOpen: false,
    });
  });

  it("exhausts the timeout retry and retains host selection on return", () => {
    const first = start(idle, true);
    const timeout = transition(first, { type: "finish", attempt: first });
    expect(timeout).toMatchObject({ kind: "error", reason: "timeout" });
    const retry = start(timeout);
    expect(retry).toMatchObject({ mode: "retry", timeout: true });
    const exhausted = transition(retry, { type: "finish", attempt: retry });
    expect(exhausted).toMatchObject({ kind: "error", reason: "exhausted" });
    expect(transition(exhausted, { type: "start" })).toBe(exhausted);
    expect(transition(exhausted, { type: "switch" })).toEqual({ ...idle, notice: "switched" });
  });

  it("reconnects or recovers from interruption without retaining the disclosure", () => {
    const preview: Session = { kind: "preview", host: hosts[2], actionsOpen: true };
    expect(start(preview)).toMatchObject({ mode: "reconnect", host: hosts[2] });
    const retry = start(transition(preview, { type: "interrupt" }));
    expect(retry).toMatchObject({ mode: "retry", timeout: false });
    expect(transition(retry, { type: "finish", attempt: retry })).toEqual({ ...preview, actionsOpen: false });
  });
});
