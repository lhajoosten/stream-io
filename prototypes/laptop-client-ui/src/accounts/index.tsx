import { useEffect, useRef, useState, type PropsWithChildren } from "react";
import { AccountSections, type AccountTab } from "../preferences";
import { Flow, type Entry } from "./Flow";
import { Settings } from "./Settings";
import type { Session } from "./api";
import "./accounts.css";

type Route = { start: Entry; from: AccountTab | null };

export function Accounts({ children }: PropsWithChildren) {
  const [session, setSession] = useState<Session | null>(null);
  const [route, setRoute] = useState<Route | null>({ start: { kind: "landing" }, from: null });
  const [initial, setInitial] = useState<AccountTab>("Account");
  const [notice, setNotice] = useState("");
  const channel = useRef<BroadcastChannel | null>(null);

  useEffect(() => {
    // Following an email link within this document should act like a fresh visit.
    function revisit(event: PageTransitionEvent | HashChangeEvent) {
      if ("persisted" in event ? !event.persisted : !location.hash) return;
      location.reload();
    }
    window.addEventListener("hashchange", revisit);
    window.addEventListener("pageshow", revisit);
    return () => {
      window.removeEventListener("hashchange", revisit);
      window.removeEventListener("pageshow", revisit);
    };
  }, []);

  useEffect(() => {
    if (typeof BroadcastChannel !== "function") return;
    const active = new BroadcastChannel("stream-io.account");
    channel.current = active;
    return () => {
      channel.current = null;
      active.close();
    };
  }, []);

  useEffect(() => {
    if (!session) return;
    const active = channel.current;
    function expire() {
      setSession(null);
      setRoute(null);
      setNotice("Your session changed or expired. Sign in again.");
    }
    active?.addEventListener("message", expire);
    const timer = window.setTimeout(expire, Math.max(0, Date.parse(session.expiresAt) - Date.now()));
    return () => {
      active?.removeEventListener("message", expire);
      window.clearTimeout(timer);
    };
  }, [session]);

  function changed(next: Session | null) {
    setSession(next);
    channel.current?.postMessage("changed");
  }

  const flow = route && (
    <Flow
      start={route.start}
      session={session}
      changed={changed}
      done={(next, message = "") => {
        if (next !== session) changed(next);
        setNotice(message);
        setRoute(null);
      }}
    />
  );
  if (route?.from === null) return flow;

  return (
    <AccountSections.Provider
      value={{
        flow,
        initial,
        settings: (
          <Settings
            session={session}
            notice={notice}
            onOpen={(start, tab) => {
              setInitial(tab);
              setRoute({ start, from: tab });
            }}
          />
        ),
      }}
    >
      {children}
    </AccountSections.Provider>
  );
}
