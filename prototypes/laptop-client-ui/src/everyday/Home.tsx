import { Panel, PanelPair } from "../ui/Panel";
import { DevicePanel } from "./DevicePanel";
import { Actions } from "../ui/Actions";
import { Button } from "../ui/Button";
import { useLayoutEffect, useRef } from "react";
import { Icon } from "../Icon";
import type { Preferences } from "../preferences";
import { Devices } from "./Devices";
import type { Bookmark } from "./pairing";

import type { Removal, Session } from "./useRehearsal";

export function ConfirmRemoval({
  action,
  active,
  cancel,
  confirm,
}: {
  action: Removal;
  active: boolean;
  cancel: () => void;
  confirm: () => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    return () => dialog.close();
  }, []);

  return (
    <dialog
      className="ep-panel ep-confirm"
      ref={ref}
      aria-labelledby="remove-title"
      aria-describedby="remove-body"
      onCancel={cancel}
    >
      <h2 id="remove-title">{action === "forget" ? "Forget this PC?" : "Revoke laptop access?"}</h2>
      <p id="remove-body">
        {action === "forget"
          ? "This removes the laptop’s local association and this PC’s quality choice."
          : "This immediately blocks this laptop on the gaming PC and removes the practice pairing."}
        {active && " The session will end and the game will keep running."} Local volume, mute and themes
        stay. Pair again to reconnect.
      </p>
      <Actions className="ep-actions">
        <Button variant="secondary" onClick={cancel}>
          Cancel
        </Button>
        <Button onClick={confirm}>{action === "forget" ? "Confirm forget" : "Confirm revocation"}</Button>
      </Actions>
    </dialog>
  );
}

export function Empty({
  pair,
  host,
  start,
  demo,
}: {
  pair: Bookmark | null;
  host: boolean;
  start: (resume: boolean) => void;
  demo: () => void;
}) {
  const draft = pair && pair.step !== "changed";
  return (
    <Panel className="ep-panel ep-hero grid-cols-(--panel-pair) items-center">
      <div>
        <span className="ep-kicker">{host ? "Idle" : "No saved PC"}</span>
        <h2>
          {draft
            ? "Pick up where you left off"
            : host
              ? "Prepare your gaming PC"
              : "Bring your game to the laptop"}
        </h2>
        <p>
          {host
            ? "The gaming PC runs your game. You choose the display and approve each session here. Sharing, audio and input are off."
            : "Pair one gaming PC, try a generated scene and choose when to connect. Start on your laptop with both devices nearby."}
        </p>
        {draft && (
          <p>
            Resume keeps the names you confirmed and your place in setup. It won’t extend the two-minute
            comparison window.
          </p>
        )}
        {pair?.step === "changed" && (
          <p>PC address changed. Confirm the new endpoint on both devices by pairing again.</p>
        )}
        <Actions className="ep-actions">
          <Button onClick={() => start(!!draft)} leading={<Icon name={draft ? "retry" : "monitor"} />}>
            {draft ? "Resume setup" : host ? "Start on laptop" : "Pair a PC"}
          </Button>
          {draft && (
            <Button variant="secondary" onClick={() => start(false)}>
              {host ? "Start over" : "Pair a PC"}
            </Button>
          )}
          {!host && (
            <Button variant="secondary" onClick={demo} leading={<Icon name="offline" />}>
              Offline demo
            </Button>
          )}
        </Actions>
      </div>
      <Devices />
    </Panel>
  );
}

export function TestChoice({ test, done, home }: { test: () => void; done?: boolean; home?: () => void }) {
  return (
    <Panel className={done ? "ep-panel ep-hero grid-cols-(--panel-pair) items-center" : "ep-aside"}>
      {!done && <Devices paired />}
      <div>
        <h2>{done ? "Both devices confirmed" : "Check playback first"}</h2>
        {done && <p>This laptop is paired in the rehearsal. Nothing is connected.</p>}
        <p>
          This simulation shows a generated scene locally. It doesn’t test your LAN or share your desktop,
          audio or input.
        </p>
        <Actions className="ep-actions">
          <Button variant={done ? "primary" : "secondary"} onClick={test} leading={<Icon name="play" />}>
            Test your setup
          </Button>
          {home && (
            <Button variant="secondary" onClick={home}>
              Return home
            </Button>
          )}
        </Actions>
      </div>
      {done && <Devices paired />}
    </Panel>
  );
}

export function Laptop({
  pair,
  prefs,
  session,
  connect,
  review,
  stop,
  forget,
  test,
  view,
  change,
}: {
  pair: Bookmark;
  prefs: Preferences;
  session: Session;
  connect: () => void;
  review: () => void;
  stop: () => void;
  forget: () => void;
  test: () => void;
  view: () => void;
  change: () => void;
}) {
  const idle = session.phase === "idle";
  const requested = session.phase === "requested";
  const pending = session.phase === "connecting" || requested;
  return (
    <PanelPair className="ep-layout gap-[22px]">
      <DevicePanel
        device="monitor"
        name={pair.pc}
        status="Saved PC"
        fullWidth={!requested && !idle}
        description={
          <p role={pending ? "status" : undefined}>
            {idle
              ? "Availability · Not checked"
              : requested
                ? "Request sent · Sharing off"
                : pending
                  ? "Checking this pairing…"
                  : "Connected · Sharing"}
          </p>
        }
        stats={
          <>
            <div>
              <dt>Quality request</dt>
              <dd>{prefs.quality}</dd>
            </div>
            <div>
              <dt>Local volume</dt>
              <dd>
                {prefs.volume}%{prefs.muted && " · Muted"}
              </dd>
            </div>
          </>
        }
        actions={
          <Actions className="ep-actions">
            {idle && <Button onClick={connect}>Connect</Button>}
            {session.phase === "sharing" && <Button onClick={view}>View on laptop</Button>}
            {!idle && (
              <Button
                data-ep-focus
                aria-describedby={requested ? "ep-wait" : undefined}
                variant="secondary"
                onClick={stop}
              >
                {pending ? "Cancel" : "Disconnect"}
              </Button>
            )}
            {requested && <Button onClick={review}>Review on gaming PC</Button>}
            {session.phase !== "connecting" && (
              <Button variant="link" className="ep-link" onClick={forget}>
                Forget this PC
              </Button>
            )}
          </Actions>
        }
      >
        {prefs.working && (
          <p>
            You marked {prefs.working} as working in the rehearsal.
            {prefs.limited &&
              prefs.working === "High Quality" &&
              " The simulated limit now prevents that choice."}
          </p>
        )}
        <p>
          {requested
            ? "Switch to the gaming PC to review the request, or cancel here. Picture, audio and input are off."
            : idle || pending
              ? "Connect to request a session. The gaming PC must approve sharing each time."
              : "Use the gaming PC to manage permissions. Disconnecting leaves the game running."}
        </p>
      </DevicePanel>
      {requested && (
        <aside className="ep-aside">
          <Devices paired />
          <h2>Next on {pair.pc}</h2>
          <p id="ep-wait">Waiting for the gaming PC to approve or decline the request from {pair.laptop}.</p>
        </aside>
      )}
      {idle && (
        <>
          <TestChoice test={test} />
          <details className="ep-fixtures">
            <summary>Simulation controls</summary>
            <Button variant="secondary" onClick={change}>
              Change PC address
            </Button>
          </details>
        </>
      )}
    </PanelPair>
  );
}
