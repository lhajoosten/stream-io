import { useLayoutEffect, useRef } from "react";
import { Icon } from "../Icon";
import type { Preferences } from "../preferences";
import { Devices } from "./Devices";
import type { Bookmark } from "./pairing";

export type Display = "Display 1" | "Display 2";
export type Removal = "forget" | "revoke";
export type Session =
  | { phase: "idle" | "connecting" | "requested" }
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
        {draft && <p>Resume keeps the names you confirmed and your place in setup. It won’t extend the two-minute comparison window.</p>}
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
        <p>This simulation shows a generated scene locally. It doesn’t test your LAN or share your desktop, audio or input.</p>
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

export function Laptop({ pair, prefs, session, connect, review, stop, forget, test, view, change }: {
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
    <div className="ep-layout">
      <section className="ep-panel">
        <span className="ep-kicker">Saved PC</span>
        <div className="ep-device">
          <span className="host-icon"><Icon name="monitor" /></span>
          <div>
            <h2>{pair.pc}</h2>
            <p role={pending ? "status" : undefined}>{idle ? "Availability · Not checked" : requested ? "Request sent · Sharing off" :
              pending ? "Checking this pairing…" : "Connected · Sharing"}</p>
          </div>
        </div>
        <dl className="ep-stats">
          <div><dt>Quality request</dt><dd>{prefs.quality}</dd></div>
          <div><dt>Local volume</dt><dd>{prefs.volume}%{prefs.muted && " · Muted"}</dd></div>
        </dl>
        {prefs.working && <p>You marked {prefs.working} as working in the rehearsal.
          {prefs.limited && prefs.working === "High Quality" && " The simulated limit now prevents that choice."}
        </p>}
        <p>{requested ? "Switch to the gaming PC to review the request, or cancel here. Picture, audio and input are off."
          : idle || pending
          ? "Connect to request a session. The gaming PC must approve sharing each time."
          : "Use the gaming PC to manage permissions. Disconnecting leaves the game running."}</p>
        <div className="ep-actions">
          {idle && <button className="action" type="button" onClick={connect}>Connect</button>}
          {session.phase === "sharing" && <button className="action" type="button" onClick={view}>View on laptop</button>}
          {!idle && <button data-ep-focus aria-describedby={requested ? "ep-wait" : undefined} className="action secondary" type="button" onClick={stop}>
            {pending ? "Cancel" : "Disconnect"}
          </button>}
          {requested && <button type="button" className="action" onClick={review}>Review on gaming PC</button>}
          {session.phase !== "connecting" && <button type="button" className="ep-link" onClick={forget}>Forget this PC</button>}
        </div>
      </section>
      {requested && <aside className="ep-aside">
        <Devices paired />
        <h2>Next on {pair.pc}</h2>
        <p id="ep-wait">Waiting for the gaming PC to approve or decline the request from {pair.laptop}.</p>
      </aside>}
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
  const requested = session.phase === "requested";
  const status = sharing ? "Sharing" : requested ? "Request pending · Sharing off" : "Paired · Not connected";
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
        </> : requested ?
          <p>Decline to keep sharing off. The laptop stays paired and can ask again.</p>
          : <p>Connect from the laptop to request a session.</p>}
        <div className="ep-actions">
          {requested && <button type="button" className="action secondary" onClick={stop}>Decline</button>}
          <button type="button" className="ep-link" onClick={revoke}>Revoke laptop access</button>
        </div>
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
          if (requested && display) approve(data.has("audio"), data.has("input"));
        }}>
          <h2>Share one display</h2>
          {!requested && <p>Choose the display to offer. Sharing stays off until you approve a request from the laptop.</p>}
          <label className="ep-field">Selected display
            <select value={display ?? ""} onChange={(e) => choose(e.target.value as Display || null)}>
              <option value="" disabled>Choose a display</option>
              {(["Display 1", "Display 2"] as const).map(item =>
                !missing.includes(item) && <option key={item}>{item}</option>)}
            </select>
          </label>
          {!display && <p>Select a new display before sharing.{missing.length === 2 && " Restore a display in Simulation controls."}</p>}
          {requested && <>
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
