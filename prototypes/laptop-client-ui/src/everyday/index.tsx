import { useContext, useEffect, useEffectEvent, useLayoutEffect, useRef, useState } from "react";
import { Icon } from "../Icon";
import { ThemePicker, type useAppearance } from "../ThemePicker";
import { LastSession, useInsights } from "../insights";
import { Player } from "../player";
import { AccountSections, forgetPlaybackPreferences, PreferencesPanel, usePreferences } from "../preferences";
import { ConfirmRemoval, Empty, Host, Laptop, TestChoice, type Display, type Removal, type Session } from "./Home";
import { defaults, expired, key, useBookmark, type Bookmark } from "./pairing";
import { Setup } from "./Setup";
import "./everyday.css";

export type Role = "host" | "laptop";
type Screen = "home" | "setup" | "done" | "preferences" | "last" | "test" | "play";
type End = Extract<Session, { reason: string }>["reason"];

export function Everyday({ role, setRole, appearance, onDemo }: {
  role: Role;
  setRole: (next: Role) => void;
  appearance: ReturnType<typeof useAppearance>;
  onDemo: () => void;
}) {
  const [screen, setScreen] = useState<Screen>("home");
  const accounts = useContext(AccountSections);
  const [session, setSession] = useState<Session>({ phase: "idle" });
  const [notice, setNotice] = useState("");
  const [dialog, setDialog] = useState<Removal | null>(null);
  const [display, setDisplay] = useState<Display | null>("Display 1");
  const [missing, setMissing] = useState<Display[]>([]);
  const [hold, setHold] = useState(false);
  const { pair, issue, current, save } = useBookmark();
  const paired = pair?.step === "paired";
  const insights = useInsights();
  const laptop = usePreferences("laptop", paired || pair?.step === "removing" ? pair.attempt : undefined);
  const host = usePreferences("host");
  const home = useRef<HTMLDivElement>(null);
  const idle = session.phase === "idle";
  const ending = session.phase === "stopping" || session.phase === "uncertain";
  const removing = pair?.step === "removing";
  const controls = !removing && screen === "home" && !ending && session.phase !== "connecting";
  const player = screen === "play" || screen === "test";

  function go(next: Screen, device: Role, message = "") {
    setScreen(next);
    setRole(device);
    setNotice(message);
  }

  function leave(device: Role, message = "") {
    setSession({ phase: "idle" });
    setDialog(null);
    setHold(false);
    go("home", device, message);
  }

  function recheck() {
    if (current()) return true;
    if (player) insights.end("Practice pairing changed");
    leave("laptop", "The practice pairing changed. Check the saved device before continuing.");
    return false;
  }

  const checkOtherWindow = useEffectEvent((event: StorageEvent) => {
    if (event.key === key || event.key === null) recheck();
  });
  useEffect(() => {
    const changed = (event: StorageEvent) => checkOtherWindow(event);
    window.addEventListener("storage", changed);
    return () => window.removeEventListener("storage", changed);
  }, []);

  useLayoutEffect(() => {
    const section = home.current;
    const target = section?.querySelector<HTMLElement>("[data-ep-focus]") ?? section?.querySelector("h1");
    if (target) {
      if (target.tagName === "H1") target.tabIndex = -1;
      target.focus();
      if (target.tagName === "H1") window.scrollTo(0, 0);
    }
  }, [screen, role, pair?.step, session.phase]);

  function reject(message: string) {
    if (!recheck()) return;
    save(null);
    leave("laptop", message);
  }

  function reviewOnHost() {
    if (recheck()) setRole("host");
  }

  function setup(next: Bookmark) {
    if (!recheck()) return;
    if (expired(next)) return reject("Confirmation expired. Pair again and compare both devices.");
    save(next);
    if (next.step === "paired") go("done", "laptop");
    else go("setup", next.step === "host" ? "host" : "laptop");
  }

  function start(resume: boolean) {
    setup(resume && pair ? pair : {
      step: "laptop", ...defaults, endpoint: pair?.endpoint ?? "A", started: Date.now(),
      attempt: Math.floor(Math.random() * Number.MAX_SAFE_INTEGER) + 1,
    });
  }

  function remove() {
    save(null);
    forgetPlaybackPreferences();
  }

  function finish(reason: End) {
    if (reason === "forget") {
      remove();
      leave("laptop", "PC removed from this rehearsal. Pair again to reconnect.");
    } else if (reason === "revoke") {
      leave("host", "Laptop blocked in this rehearsal. Pair again to reconnect.");
    } else if (reason === "lost") {
      leave("host", "Display removed. Sharing stopped. Select a new display before connecting again.");
    } else {
      leave(role, "Disconnected. Picture cleared, audio off and input released. Game still running.");
    }
  }

  function stop(reason: End) {
    if (!recheck()) return;
    setDialog(null);
    if (reason === "revoke") remove();
    if (idle) return finish(reason);
    // Keep the bookmark until teardown, but fence it against a reload
    // between confirmation and cleanup. No session survives navigation.
    if (reason === "forget" && pair) save({ ...pair, step: "removing" });
    if (reason === "stop" && (session.phase === "connecting" || session.phase === "requested")) {
      return leave("laptop", role === "host"
        ? `${pair?.pc} declined the request. Nothing was shared. You can connect again.`
        : "Connection canceled. Nothing was shared.");
    }
    setNotice("");
    setSession({ phase: "stopping", reason });
  }

  // Each object owns one bounded synthetic transition. A replacement cancels
  // its timer, and an already queued result must still match the active object.
  const complete = useEffectEvent((attempt: Session) => {
    if (session !== attempt || !recheck()) return;
    if (attempt.phase === "connecting" && paired) {
      setSession({ phase: "requested" });
    } else if (attempt.phase === "stopping") {
      if (hold) setSession({ ...attempt, phase: "uncertain" });
      else finish(attempt.reason);
    }
  });
  useEffect(() => {
    if (session.phase !== "connecting" && session.phase !== "stopping") return;
    const timer = window.setTimeout(() => complete(session), 750);
    return () => window.clearTimeout(timer);
  }, [session]);

  function dropDisplay() {
    if (display) setMissing([...missing, display]);
    setDisplay(null);
  }

  function loseDisplay() {
    dropDisplay();
    if (idle) setNotice("Display removed. Select a new display before sharing.");
    else stop("lost");
  }

  function test() {
    if (paired && idle && recheck()) go("test", "laptop");
  }

  function play() {
    if (paired && session.phase === "sharing" && recheck()) go("play", "laptop");
  }

  // Keep the rehearsal mounted, including unsaved preferences and the current role.
  if (accounts?.flow) return accounts.flow;

  const title = ending ? (session.phase === "uncertain" ? "Cleanup unconfirmed" : "Stopping session…")
    : removing ? "Finish removing this PC"
    : screen === "done" ? "Practice pairing complete"
    : session.phase === "connecting" ? `Connecting to ${pair?.pc}…`
    : session.phase === "requested" ? role === "host" ? `Request from ${pair?.laptop}` : `Waiting for ${pair?.pc} to approve`
    : role === "host" ? "Gaming PC control center" : "Everyday play";

  return (
    <main className="shell" onKeyDownCapture={(event) => {
      if (event.repeat && (event.key === "Enter" || event.key === " ")) event.preventDefault();
    }}>
      <header className="topbar ep-topbar">
        <span className="brand">
          <span className="brand-mark" aria-hidden="true"><i /><i /><i /></span>
          Stream I/O
        </span>
        <span className="client">
          <Icon name={role === "host" ? "monitor" : "laptop"} /> {role === "host" ? "Gaming PC" : "Laptop"}
        </span>
        <span className="mode"><Icon name="offline" /> Simulation</span>
        <ThemePicker disabled={false} />
      </header>
      <p className="ep-banner">{accounts
        ? "Play is simulated · Accounts are optional · No capture or remote control"
        : "Local rehearsal only · Fictional devices · No network, capture or remote control"}</p>
      {appearance.temporary && <p className="ep-banner" role="status">Theme couldn’t be saved and may reset on reload.</p>}
      {issue && <p className="ep-banner" role="alert">
        {issue === "invalid" ? "Unreadable practice pairing. Start again with Pair a PC."
          : issue === "stale" ? "Storage unavailable. Changes apply here only. An older practice pairing may return after reload."
          : "Practice data unavailable. New progress may be lost on reload."}
      </p>}
      {screen === "preferences" ?
        <PreferencesPanel role={role} prefs={role === "host" ? host : laptop} paired={paired}
          onResetAppearance={appearance.reset} onBack={() => go("home", role)} />
      : screen === "last" ?
        <LastSession insights={insights} onBack={() => go("home", "laptop")} />
      : player ?
        <Player kind={screen === "play" ? "play" : "test"} prefs={laptop} insights={insights}
          audioAllowed={session.phase === "sharing" && session.audio}
          inputAllowed={session.phase === "sharing" && session.input}
          pcName={pair?.pc}
          onExit={() => leave("laptop")}
          onRetry={() => {
            if (recheck()) leave("laptop", "Choose Connect to send a new request. Approve sharing again on the gaming PC.");
          }}
          onDisplayLost={dropDisplay} onReturnToHost={() => leave("host", "Display removed. Choose another display before sharing again.")}
          onAbandon={onDemo} onAccessRevoked={remove}
          onRevoke={() => leave("laptop", "Access revoked. Pair again before connecting.")} />
      : <div className="ep" ref={home} onClickCapture={(event) => {
          if (event.detail > 1 && (event.target as HTMLElement).closest("button")) event.stopPropagation();
        }}>
        {controls && <nav className="ep-nav" aria-label="Rehearsal">
          <div className="ep-tabs">
            <button type="button" aria-pressed={role === "laptop"} onClick={() => go("home", "laptop")}>
              <Icon name="laptop" /> Laptop
            </button>
            <button type="button" aria-pressed={role === "host"} onClick={() => go("home", "host")}>
              <Icon name="monitor" /> Host center
            </button>
          </div>
          {idle && <div>
            {role === "laptop" && insights.hasSummary &&
              <button type="button" className="ep-link" onClick={() => go("last", role)}>Last session</button>}
            <button type="button" className="ep-link" onClick={() => go("preferences", role)}>Preferences</button>
            {(paired || role === "host") &&
              <button type="button" className="ep-link" onClick={onDemo}>Offline demo</button>}
          </div>}
        </nav>}
        {screen === "setup" && pair && pair.step !== "paired" && pair.step !== "changed" && pair.step !== "removing" ?
          <Setup key={pair.step} pair={pair} step={pair.step} advance={setup} reject={reject} demo={onDemo}
            waiting={pair.step === "checkLaptop" && role === "laptop"} review={reviewOnHost}
            cancel={() => leave(role, "Setup paused. Nothing is paired.")} />
        : <>
          <div className="ep-title">
            <h1>{title}</h1>
            <p role="status">{notice}</p>
          </div>
          {ending ?
            <section className="ep-panel">
              <h2>{session.reason === "lost" ? "Display removed" : "Sharing off"}</h2>
              <p>Picture cleared, audio stopped and input released. Waiting for the session to close before another connection.</p>
              {session.phase === "uncertain" && <div className="ep-actions">
                <button type="button" className="action" data-ep-focus onClick={() => {
                  setHold(false);
                  setSession({ ...session, phase: "stopping" });
                }}>Retry cleanup</button>
                <button type="button" className="action secondary" onClick={onDemo}>Exit simulation</button>
              </div>}
            </section>
          : removing ?
            <section className="ep-panel">
              <p>Removal was interrupted. The local rehearsal has ended. This PC cannot connect.</p>
              <button type="button" className="action" onClick={() => stop("forget")}>Finish removal</button>
            </section>
          : screen === "done" ?
            <TestChoice done test={test} home={() => go("home", "laptop")} />
          : !paired ?
            <Empty pair={pair} host={role === "host"} start={start} demo={onDemo} />
          : role === "host" ?
            <Host pair={pair} session={session} display={display} missing={missing}
              choose={setDisplay} hold={hold} setHold={setHold} restore={() => setMissing([])}
              approve={(audio, input) => {
                if (recheck()) {
                  setNotice("");
                  setSession({ phase: "sharing", audio, input });
                }
              }}
              stop={() => stop("stop")} view={play} revoke={() => setDialog("revoke")} lose={loseDisplay} />
          : <Laptop key={session.phase} pair={pair} prefs={laptop} session={session} test={test} view={play}
              review={reviewOnHost}
              connect={() => {
                if (recheck()) {
                  setNotice("");
                  setSession({ phase: "connecting" });
                }
              }}
              stop={() => stop("stop")} forget={() => setDialog("forget")} change={() => {
                if (recheck()) {
                  save({ ...pair, step: "changed", endpoint: pair.endpoint === "A" ? "B" : "A" });
                  forgetPlaybackPreferences();
                }
              }} />}
        </>}
        {dialog && <ConfirmRemoval action={dialog} active={!idle} cancel={() => setDialog(null)} confirm={() => stop(dialog)} />}
      </div>}
    </main>
  );
}
