import { useLayoutEffect, useRef } from "react";
import { Icon } from "../Icon";
import type { Preferences } from "../preferences";
import { Devices } from "./Devices";
import type { Bookmark } from "./pairing";

export type Display = "Display 1" | "Display 2";
export type Removal = "forget" | "revoke";
export type Session =
  | { phase: "idle" | "connecting" | "connected" }
  | { phase: "sharing"; audio: boolean; input: boolean }
  | { phase: "stopping" | "uncertain"; reason: Removal | "stop" | "lost" };

export function ConfirmRemoval({ action, active, cancel, confirm }: {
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
    <dialog className="ep-panel ep-confirm" ref={ref} aria-labelledby="remove-title"
      aria-describedby="remove-body" onCancel={cancel}>
      <h2 id="remove-title">{action === "forget" ? "Forget this PC?" : "Revoke laptop access?"}</h2>
      <p id="remove-body">
        {action === "forget"
          ? "This removes the laptop’s local association and this PC’s quality choice."
          : "This immediately blocks this laptop on the gaming PC and removes the practice pairing."}
        {active && " The session will end and the game will keep running."}
        {" "}Local volume, mute and themes stay. Pair again to reconnect.
      </p>
      <div className="ep-actions">
        <button type="button" className="action secondary" onClick={cancel}>Cancel</button>
        <button type="button" className="action" onClick={confirm}>
          {action === "forget" ? "Confirm forget" : "Confirm revocation"}
        </button>
      </div>
    </dialog>
  );
}

export function Empty({ pair, host, start, demo }: {
  pair: Bookmark | null;
  host: boolean;
  start: (resume: boolean) => void;
  demo: () => void;
}) {
  const draft = pair && pair.step !== "changed";
  return (
    <section className="ep-panel ep-hero">
      <div>
        <span className="ep-kicker">{host ? "Idle" : "No saved PC"}</span>
        <h2>{draft ? "Pick up where you left off" : host ? "Prepare your gaming PC" : "Bring your game to the laptop"}</h2>
        <p>{host
          ? "The gaming PC runs your game. You choose the display and approve each session here. Sharing, audio and input are off."
          : "Pair one gaming PC, try a generated scene and choose when to connect. Start on your laptop with both devices nearby."}</p>
        {draft && <p>Resume to recheck the last confirmed step, or start a new pairing.</p>}
        {pair?.step === "changed" &&
          <p>PC address changed. Confirm the new endpoint on both devices by pairing again.</p>}
        <div className="ep-actions">
          <button type="button" className="action" onClick={() => start(!!draft)}>
            <Icon name={draft ? "retry" : "monitor"} />
            {draft ? "Resume setup" : host ? "Start on laptop" : "Pair a PC"}
          </button>
          {draft && <button type="button" className="action secondary" onClick={() => start(false)}>{host ? "Start over" : "Pair a PC"}</button>}
          {!host && <button type="button" className="action secondary" onClick={demo}>
            <Icon name="offline" /> Offline demo
          </button>}
        </div>
      </div>
      <Devices />
    </section>
  );
}

export function TestChoice({ test, done, home }: { test: () => void; done?: boolean; home?: () => void }) {
  return (
    <section className={done ? "ep-panel ep-hero" : "ep-aside"}>
      {!done && <Devices paired />}
      <div>
        <h2>{done ? "Both devices confirmed" : "Check playback first"}</h2>
        {done && <p>This laptop is paired in the rehearsal. Nothing is connected.</p>}
        <p>A real test would send a generated scene over your LAN. This rehearsal runs locally with desktop, audio and input off.</p>
        <div className="ep-actions">
          <button type="button" className={done ? "action" : "action secondary"} onClick={test}>
            <Icon name="play" /> Test your setup
          </button>
          {home && <button type="button" className="action secondary" onClick={home}>Return home</button>}
        </div>
      </div>
      {done && <Devices paired />}
    </section>
  );
}

export function Laptop({ pair, prefs, session, connect, stop, forget, test, view, change }: {
  pair: Bookmark;
  prefs: Preferences;
  session: Session;
  connect: () => void;
  stop: () => void;
  forget: () => void;
  test: () => void;
  view: () => void;
  change: () => void;
}) {
  const idle = session.phase === "idle";
  const pending = session.phase === "connecting";
  return (
    <div className="ep-layout">
      <section className="ep-panel">
        <span className="ep-kicker">Saved PC</span>
        <div className="ep-device">
          <span className="host-icon"><Icon name="monitor" /></span>
          <div>
            <h2>{pair.pc}</h2>
            <p role={pending ? "status" : undefined}>{idle ? "Availability · Not checked" : pending ? "Checking this pairing…" :
              session.phase === "sharing" ? "Connected · Sharing" : "Connected · Sharing off"}</p>
          </div>
        </div>
        <dl className="ep-stats">
          <div><dt>Quality request</dt><dd>{prefs.quality}</dd></div>
          <div><dt>Local volume</dt><dd>{prefs.volume}%{prefs.muted && " · Muted"}</dd></div>
        </dl>
        {prefs.working && <p>You marked {prefs.working} as working in the rehearsal.
          {prefs.limited && prefs.working === "High Quality" && " The simulated limit now prevents that choice."}
        </p>}
        <p>{idle || pending
          ? "Connect to request a session. The gaming PC must approve sharing each time."
          : "Use the gaming PC to manage permissions. Disconnecting leaves the game running."}</p>
        <div className="ep-actions">
          {idle && <button className="action" type="button" onClick={connect}>Connect</button>}
          {session.phase === "sharing" && <button className="action" type="button" onClick={view}>View on laptop</button>}
          {!idle && <button data-ep-focus className="action secondary" type="button" onClick={stop}>
            {pending ? "Cancel" : "Disconnect"}
          </button>}
          {!pending && <button type="button" className="ep-link" onClick={forget}>Forget this PC</button>}
        </div>
      </section>
      {idle && <>
        <TestChoice test={test} />
        <details className="ep-fixtures">
          <summary>Simulation controls</summary>
          <button type="button" className="action secondary" onClick={change}>Change PC address</button>
        </details>
      </>}
    </div>
  );
}

export function Host({ pair, session, display, missing, choose, approve, stop, view, revoke, lose, hold, setHold, restore }: {
  pair: Bookmark;
  session: Session;
  display: Display | null;
  missing: Display[];
  choose: (value: Display | null) => void;
  approve: (audio: boolean, input: boolean) => void;
  stop: () => void;
  view: () => void;
  revoke: () => void;
  lose: () => void;
  hold: boolean;
  setHold: (value: boolean) => void;
  restore: () => void;
}) {
  const sharing = session.phase === "sharing";
  const connected = session.phase === "connected";
  const status = sharing ? "Sharing" : connected ? "Connected · Sharing off" : "Paired · Not connected";
  return (
    <div className="ep-layout">
      <section className="ep-panel">
        <span className="ep-kicker">{status}</span>
        <div className="ep-device">
          <span className="host-icon"><Icon name="laptop" /></span>
          <div>
            <h2>{pair.laptop}</h2>
            <p>{sharing ? `Viewing ${display}` : "No display shared"}</p>
          </div>
        </div>
        <dl className="ep-stats">
          <div><dt>Audio</dt><dd>{sharing && session.audio ? "Allowed" : "Off"}</dd></div>
          <div><dt>Input</dt><dd>{sharing && session.input ? "Allowed" : "Off"}</dd></div>
        </dl>
        {sharing ? <>
          <p>Stopping clears the laptop picture, ends audio and releases input. The game keeps running and the laptop stays paired.</p>
          <div className="ep-actions">
            <button type="button" className="action" data-ep-focus onClick={stop}><Icon name="close" /> Stop sharing</button>
          </div>
        </> : connected ?
          <div className="ep-actions">
            <button type="button" className="action secondary" onClick={stop}>Disconnect</button>
          </div> : <p>Connect from the laptop to request a session.</p>}
        <button type="button" className="ep-link" onClick={revoke}>Revoke laptop access</button>
      </section>
      {sharing ?
        <section className="ep-aside">
          <Devices paired />
          <h2>{display}</h2>
          <p>Only this display is shared for the current session. Open the laptop view to see the simulated scene.</p>
          <button type="button" className="action secondary" onClick={view}>View on laptop</button>
        </section> :
        <form className="ep-panel" onSubmit={(event) => {
          event.preventDefault();
          const data = new FormData(event.currentTarget);
          if (connected && display) approve(data.has("audio"), data.has("input"));
        }}>
          <h2>Share one display</h2>
          {!connected && <p>Choose the display to offer. Sharing stays off until you approve a request from the laptop.</p>}
          <label className="ep-field">Selected display
            <select value={display ?? ""} onChange={(e) => choose(e.target.value as Display || null)}>
              <option value="" disabled>Choose a display</option>
              {(["Display 1", "Display 2"] as const).map(item =>
                !missing.includes(item) && <option key={item}>{item}</option>)}
            </select>
          </label>
          {!display && <p>Select a new display before sharing.{missing.length === 2 && " Restore a display in Simulation controls."}</p>}
          {connected && <>
            <p>Approval applies only to this session on {pair.laptop}.</p>
            <div className="ep-checks">
              <label><input type="checkbox" name="audio" /> Allow audio</label>
              <label><input type="checkbox" name="input" /> Allow input</label>
            </div>
            <button type="submit" className="action" disabled={!display}>Approve sharing</button>
          </>}
        </form>}
      <details className="ep-fixtures">
        <summary>Simulation controls</summary>
        <label><input type="checkbox" checked={hold} onChange={(e) => setHold(e.target.checked)} /> Delay cleanup confirmation</label>
        {display && <button type="button" className="action secondary" onClick={lose}>Remove selected display</button>}
        {missing.length > 0 && <button type="button" className="action secondary" onClick={restore}>Restore displays</button>}
      </details>
    </div>
  );
}
