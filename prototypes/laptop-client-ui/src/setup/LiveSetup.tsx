import { SetupWindow, Screen, Heading, Note, Actions, Button } from "./Controls";
import { useCallback, useEffect, useRef, useState } from "react";
import { bridge, desktopMode, homeMode, useSetup } from "./bridge";
import {
  presenters,
  readLive,
  requestLabel,
  startAction,
  type Choice,
  type LiveAction,
  type LiveSession,
  type Role,
} from "./live";
import { Presets, Review } from "./LiveOptions";
import { DeviceHome } from "./DeviceHome";
import { LiveResultView } from "./LiveResultView";
import { liveOutcome } from "./liveEvidence";

const lost = { kind: "unknown" } as const;
const idle = { kind: "idle" } as const;

type Selection = { choice: Choice; reviewing: boolean; retry?: "same" | "saved"; stopped?: boolean };

function Trial({ role }: { role: Role }) {
  const [selection, setSelection] = useState<Selection>();
  const [motion, setMotion] = useState(false);
  const [adapter, setAdapter] = useState(0);
  const choice = selection?.choice;
  const retry = selection?.retry;
  const reviewing = selection?.reviewing;
  const recoveryBlocked = !!retry || !!selection?.stopped;
  const main = useRef<HTMLElement>(null);
  const primary = useRef<HTMLButtonElement>(null);
  const read = useCallback(
    (reply: unknown, action: LiveAction) => {
      if (!choice) throw new Error();
      return readLive(reply, action, role, choice, recoveryBlocked);
    },
    [choice, role, recoveryBlocked],
  );
  const { session, request } = useSetup<LiveAction, LiveSession>({
    status: "live_status",
    stop: "live_stop",
    read,
    lost,
    idle,
  });
  const laptop = role === "laptop";

  const stopping = session.kind === "active" && session.stopping;
  useEffect(() => {
    window.scrollTo(0, 0);
    const action = primary.current;
    (action && !action.disabled ? action : main.current)?.focus();
  }, [session.kind, reviewing, stopping]);

  function choose(next: Choice, mode?: Selection["retry"]) {
    setSelection({ choice: next, reviewing: true, retry: mode });
  }

  async function clear() {
    if (selection?.reviewing) setSelection({ ...selection, reviewing: false });
    const next = await request("live_clear", { kind: "clearing" });
    if (next?.kind === "idle") setSelection(undefined);
  }

  function cancel() {
    if (selection) setSelection({ ...selection, stopped: true });
    void request("live_stop", { kind: "active", stopping: true });
  }

  const summary = session.kind === "ended" && !reviewing ? liveOutcome(session.result) : undefined;
  const title =
    session.kind === "active" ? (stopping ? "Stopping the test" : "Live test in progress") : summary?.[0];

  // Only idle home launches can check or change pairing. Recheck after
  // clearing a result or leaving review, preserving the local adapter.
  if (homeMode === true && session.kind === "idle" && !reviewing) {
    return (
      <DeviceHome
        motion={motion}
        setMotion={setMotion}
        role={role}
        adapter={adapter}
        setAdapter={setAdapter}
        initial={choice}
        choose={choose}
      />
    );
  }

  return (
    <Screen ref={main} compact={desktopMode && reviewing}>
      <div role="status" aria-atomic="true" className={title ? undefined : "sr-only"}>
        {title && <Heading>{title}</Heading>}
      </div>
      {session.kind === "clearing" && <Heading>Clearing result</Heading>}
      {session.kind === "idle" && !reviewing && <Presets role={role} initial={choice} choose={choose} />}
      {selection && reviewing && (session.kind === "idle" || session.kind === "ended") && (
        <Review
          inAppApproval={desktopMode}
          role={role}
          adapter={homeMode === true ? adapter : undefined}
          choice={selection.choice}
          retry={!!retry}
          back={() => {
            if (retry) void clear();
            else setSelection({ ...selection, reviewing: false });
          }}
          change={(next) => choose(next)}
          start={() => {
            setSelection({ ...selection, reviewing: false });
            const action =
              retry === "same"
                ? "live_retry"
                : retry === "saved"
                  ? "live_retry_saved"
                  : startAction(selection.choice);
            void request(action, { kind: "active", stopping: false });
          }}
        />
      )}
      {session.kind === "active" && choice && (
        <>
          <p>
            Requested {requestLabel(choice.preset)} · 1080p60{laptop && ` · ${presenters[choice.presenter]}`}
          </p>
          <Actions align="end">
            <Button ref={primary} disabled={session.stopping} onClick={cancel}>
              {session.stopping ? "Stopping…" : "Stop test"}
            </Button>
          </Actions>
          {session.stopping ? (
            <p>
              {!desktopMode && "Decline any open prompt so the worker can finish. "}Wait for the local program
              to close.
            </p>
          ) : (
            <>
              {desktopMode ? (
                <p>
                  {laptop
                    ? "Keep the separate player visible for this motion test."
                    : "Start the matching motion test on the laptop within 60 seconds."}
                </p>
              ) : (
                <p>
                  If approval is still pending, check the separate prompt on this device.
                  {!laptop &&
                    " If you haven’t started the same test on the laptop yet, do so within 60 seconds of approving here."}
                </p>
              )}
              <p>
                {!desktopMode && "After both approvals, just wait for the results. "}The player may take a
                moment to close.
                {laptop && " Watch the moving counter and color bars. Escape disconnects the player."}{" "}
                <strong>Stop the test if the picture flickers.</strong>
              </p>
              <p>
                After approval, startup allows up to 20 seconds{!laptop && " plus listening time"}. Transfer
                and closing allow 30 seconds plus cleanup.
              </p>
            </>
          )}
          <Note>
            Closing this window also requests Stop.
            {!desktopMode && " Dismiss any approval prompt to finish stopping."}
          </Note>
        </>
      )}
      {session.kind === "unknown" && (
        <>
          <div role="alert">
            <Heading>Test status unavailable</Heading>
          </div>
          <p>
            Stop the test on both devices. {!desktopMode && "Decline any open prompts. "}Verify the encoder,
            player and listener have closed.
          </p>
          <Actions align="end">
            <Button variant="secondary" onClick={() => void request("live_status")}>
              Check status
            </Button>
            <Button ref={primary} onClick={cancel}>
              Stop test
            </Button>
          </Actions>
        </>
      )}
      {session.kind === "ended" && summary && choice && (
        <LiveResultView
          role={role}
          choice={choice}
          result={session.result}
          advice={summary[1]}
          clear={clear}
          primary={primary}
          review={(mode) =>
            choose(
              { preset: mode === "same" ? choice.preset : "Saved", save: false, presenter: choice.presenter },
              mode,
            )
          }
        />
      )}
    </Screen>
  );
}

export function LiveSetup({ role }: { role: unknown }) {
  const valid = (homeMode === undefined || homeMode === true) && (role === "laptop" || role === "host");
  const device = role === "host" ? "Gaming PC" : "Laptop";
  return (
    <SetupWindow
      device={valid && desktopMode ? role : undefined}
      title={valid && homeMode === true ? device : `${valid ? device + " · " : ""}Live setup test`}
      footer={
        desktopMode
          ? "Each session needs fresh approval on both devices. Pairing alone never starts a stream."
          : "Each test needs fresh approval on both devices. A saved preset grants no permissions."
      }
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
