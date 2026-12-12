import { SetupWindow, Screen, Heading, Note, Actions, Button } from "./Controls";
import { useCallback, useEffect, useRef, useState } from "react";
import { bridge, useSetup } from "./bridge";
import {
  readLive,
  requestLabel,
  startAction,
  type Choice,
  type LiveAction,
  type LiveSession,
  type Role,
} from "./live";
import { Presets, Review } from "./LiveOptions";
import { LiveResultView } from "./LiveResultView";

const lost = { kind: "unknown" } as const;
const idle = { kind: "idle" } as const;

function Trial({ role }: { role: Role }) {
  const [choice, setChoice] = useState<Choice>();
  const [review, setReview] = useState(false);
  const main = useRef<HTMLElement>(null);
  const stop = useRef<HTMLButtonElement>(null);
  const read = useCallback(
    (reply: unknown, action: LiveAction) => {
      if (!choice) throw new Error();
      return readLive(reply, action, role, choice);
    },
    [choice, role],
  );
  const { session, request } = useSetup<LiveAction, LiveSession>({
    status: "live_status",
    stop: "live_stop",
    read,
    lost,
    idle,
  });
  const laptop = role === "laptop";

  useEffect(() => {
    window.scrollTo(0, 0);
    if (session.kind === "active") stop.current?.focus();
    else main.current?.focus();
  }, [session.kind, review]);

  function choose(next: Choice) {
    setChoice(next);
    setReview(true);
  }

  async function clear(restore: boolean) {
    const next = await request("live_clear");
    if (next?.kind !== "idle") return;
    setChoice(restore ? { preset: "Saved", save: false } : undefined);
    setReview(restore);
  }

  function cancel() {
    void request("live_stop", { kind: "active", stopping: true });
  }

  return (
    <Screen ref={main}>
      {session.kind === "idle" &&
        (review && choice ? (
          <Review
            role={role}
            choice={choice}
            back={() => setReview(false)}
            change={setChoice}
            start={() => {
              void request(startAction(choice), { kind: "active", stopping: false });
            }}
          />
        ) : (
          <Presets role={role} initial={choice} choose={choose} />
        ))}
      {session.kind === "active" && choice && (
        <>
          <div role="status">
            <Heading>{session.stopping ? "Stopping the test" : "Live test in progress"}</Heading>
          </div>
          <p>Requested {requestLabel(choice.preset)} · 1080p60</p>
          <Button ref={stop} disabled={session.stopping} onClick={cancel}>
            {session.stopping ? "Stopping…" : "Stop test"}
          </Button>
          {session.stopping ? (
            <p>Decline any open prompt so the worker can finish. Wait for the local program to close.</p>
          ) : (
            <>
              <p>
                Confirm the separate local prompt to proceed.{" "}
                {laptop
                  ? "Look for the moving counter and color bars in the player. Escape disconnects."
                  : "After approval, start the same test on the laptop within 60 seconds."}
              </p>
              <p>
                After approval, startup allows up to 20 seconds{!laptop && " plus listening time"}. Transfer
                and closing allow 30 seconds plus cleanup.
              </p>
            </>
          )}
          <Note>Closing this window also requests Stop. Dismiss any approval prompt to finish stopping.</Note>
        </>
      )}
      {session.kind === "unknown" && (
        <>
          <div role="alert">
            <Heading>Test status unavailable</Heading>
          </div>
          <p>
            Stop the test on both devices. Decline any open prompts and verify the encoder, player and
            listener have closed.
          </p>
          <Actions>
            <Button onClick={cancel}>Stop test</Button>
            <Button variant="secondary" onClick={() => void request("live_status")}>
              Check status
            </Button>
          </Actions>
        </>
      )}
      {session.kind === "ended" && choice && (
        <LiveResultView role={role} choice={choice} result={session.result} clear={clear} />
      )}
    </Screen>
  );
}

export function LiveSetup({ role }: { role: unknown }) {
  const valid = role === "laptop" || role === "host";
  return (
    <SetupWindow
      title={`${valid ? (role === "host" ? "Gaming PC · " : "Laptop · ") : ""}Live setup test`}
      footer="Each test needs fresh approval on both devices. A saved preset grants no permissions."
    >
      {valid && bridge ? (
        <Trial role={role} />
      ) : (
        <Screen>
          <div role="alert">
            <Heading>Live test unavailable</Heading>
          </div>
          <p>
            Open the Windows setup window with the approved role, adapter, program and SHA-256 pin. Browser
            previews cannot connect.
          </p>
        </Screen>
      )}
    </SetupWindow>
  );
}
