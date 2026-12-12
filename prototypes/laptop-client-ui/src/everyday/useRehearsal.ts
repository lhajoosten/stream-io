import { useEffect, useEffectEvent, useState } from "react";
import { useInsights } from "../insights";
import { forgetPlaybackPreferences, usePreferences } from "../preferences";
import { defaults, expired, key, useBookmark, type Bookmark } from "./pairing";

export type Display = "Display 1" | "Display 2";
export type Removal = "forget" | "revoke";
export type Session =
  | { phase: "idle" | "connecting" | "requested" }
  | { phase: "sharing"; audio: boolean; input: boolean }
  | { phase: "stopping" | "uncertain"; reason: Removal | "stop" | "lost" };

export type Role = "host" | "laptop";
type View = "home" | "setup" | "done" | "preferences" | "last" | "test" | "play";
type End = Extract<Session, { reason: string }>["reason"];

// Pairing and session transitions share a bookmark fence. Every delayed
// transition rechecks the same attempt before it can change either role.
export function useRehearsal(role: Role, setRole: (next: Role) => void) {
  const [screen, setScreen] = useState<View>("home");
  const [session, setSession] = useState<Session>({ phase: "idle" });
  const [notice, setNotice] = useState("");
  const [dialog, setDialog] = useState<Removal | null>(null);
  const [display, setDisplay] = useState<Display | null>("Display 1");
  const [missing, setMissing] = useState<Display[]>([]);
  const [hold, setHold] = useState(false);
  const { pair, issue, current, save, clear } = useBookmark();
  const paired = pair?.step === "paired";
  const insights = useInsights();
  const laptop = usePreferences("laptop", paired || pair?.step === "removing" ? pair.attempt : undefined);
  const host = usePreferences("host");
  const idle = session.phase === "idle";
  const ending = session.phase === "stopping" || session.phase === "uncertain";
  const removing = pair?.step === "removing";
  const controls = !removing && screen === "home" && !ending && session.phase !== "connecting";

  function go(next: View, device: Role, message = "") {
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

  function recheck(removal = false) {
    if (current(removal)) return true;
    // The bookmark fence invalidated the attempt without confirming cleanup.
    insights.end("Cleanup unconfirmed");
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

  function reject(message: string) {
    if (!recheck()) return;
    clear();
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
    setup(
      resume && pair
        ? pair
        : {
            step: "laptop",
            ...defaults,
            endpoint: pair?.endpoint ?? "A",
            started: Date.now(),
            attempt: Math.floor(Math.random() * Number.MAX_SAFE_INTEGER) + 1,
          },
    );
  }

  function remove() {
    return clear(forgetPlaybackPreferences);
  }

  function retryRemoval() {
    if (idle && issue === "incomplete" && recheck() && remove()) {
      leave(role, "Practice pairing removed. Pair again to reconnect.");
    }
  }

  function finish(reason: End, revoked = issue !== "incomplete") {
    if (reason === "forget") {
      const forgotten = remove();
      insights.end(forgotten ? "PC forgotten" : "Disconnected");
      leave("laptop", forgotten ? "PC removed from this rehearsal. Pair again to reconnect." : "");
    } else if (reason === "revoke") {
      insights.end(revoked ? "Access revoked" : "Host stopped sharing");
      leave("host", revoked ? "Laptop blocked in this rehearsal. Pair again to reconnect." : "");
    } else if (reason === "lost") {
      insights.end("Display unavailable");
      leave("host", "Display removed. Sharing stopped. Select a new display before connecting again.");
    } else {
      insights.end(role === "host" ? "Host stopped sharing" : "Disconnected");
      leave(role, "Disconnected. Picture cleared, audio off and input released. Game still running.");
    }
  }

  function stop(reason: End) {
    if (!recheck(reason === "forget" || reason === "revoke")) return;
    setDialog(null);
    const revoked = reason === "revoke" && remove();
    if (idle) return finish(reason, revoked);
    // Keep the bookmark until teardown, but fence it against a reload
    // between confirmation and cleanup. No session survives navigation.
    if (reason === "forget" && pair) save({ ...pair, step: "removing" });
    if (reason === "stop" && (session.phase === "connecting" || session.phase === "requested")) {
      return leave(
        "laptop",
        role === "host"
          ? `${pair?.pc} declined the request. Nothing was shared. You can connect again.`
          : "Connection canceled. Nothing was shared.",
      );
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
    if (paired && idle && recheck()) {
      insights.start("test");
      go("test", "laptop");
    }
  }

  function play() {
    if (paired && session.phase === "sharing" && recheck()) go("play", "laptop");
  }

  function connect() {
    if (recheck()) {
      setNotice("");
      setSession({ phase: "connecting" });
    }
  }

  function approve(audio: boolean, input: boolean) {
    if (session.phase === "requested" && display && recheck()) {
      // Sharing can end before the laptop ever opens the player.
      insights.start("play");
      setNotice("");
      setSession({ phase: "sharing", audio, input });
    }
  }

  function changeAddress() {
    if (pair && recheck()) {
      save({ ...pair, step: "changed", endpoint: pair.endpoint === "A" ? "B" : "A" });
      forgetPlaybackPreferences(pair.attempt);
    }
  }

  function retryCleanup() {
    if (session.phase !== "uncertain") return;
    setHold(false);
    setSession({ ...session, phase: "stopping" });
  }

  function retry() {
    if (recheck())
      leave("laptop", "Choose Connect to send a new request. Approve sharing again on the gaming PC.");
  }

  return {
    screen,
    session,
    notice,
    controls,
    dialog,
    setDialog,
    insights,
    laptop,
    host,
    issue,
    pair,
    go,
    start,
    test,
    stop,
    retryCleanup,
    retryRemoval,
    setupControls: {
      advance: setup,
      review: reviewOnHost,
      reject,
      cancel: () => leave(role, "Setup paused. Nothing is paired."),
    },
    playerControls: {
      audioAllowed: session.phase === "sharing" && session.audio,
      inputAllowed: session.phase === "sharing" && session.input,
      pcName: pair?.pc,
      onExit: () => leave("laptop"),
      onRetry: retry,
      onDisplayLost: dropDisplay,
      onReturnToHost: () => leave("host", "Display removed. Choose another display before sharing again."),
      onAccessRevoked: () => {
        if (recheck(true) && !remove()) {
          insights.end("Host stopped sharing");
          leave("laptop");
        }
      },
      onRevoke: () => leave("laptop", "Access revoked. Pair again before connecting."),
    },
    laptopControls: {
      test,
      view: play,
      review: reviewOnHost,
      connect,
      stop: () => stop("stop"),
      forget: () => setDialog("forget"),
      change: changeAddress,
    },
    hostControls: {
      stop: () => stop("stop"),
      view: play,
      revoke: () => setDialog("revoke"),
      display,
      missing,
      choose: setDisplay,
      hold,
      setHold,
      restore: () => setMissing([]),
      approve,
      lose: loseDisplay,
    },
  };
}
