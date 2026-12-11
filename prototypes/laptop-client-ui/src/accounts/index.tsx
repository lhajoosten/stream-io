import { useEffect, useRef, useState, type PropsWithChildren, type ReactNode } from "react";
import { AccountSections, type AccountTab } from "../preferences";
import { Landscape } from "../Landscape";
import { Icon } from "../Icon";
import { Flow, type Entry } from "./Flow";
import { Link, SymbolIcon, type SymbolName } from "./Controls";
import type { Session } from "./api";
import "./accounts.css";

function Row({ icon, label, detail, children }: {
  icon: SymbolName; label: string; detail: ReactNode; children: ReactNode;
}) {
  return (
    <div className="account-row">
      <SymbolIcon name={icon} />
      <div>
        <strong>{label}</strong>
        <p>{detail}</p>
      </div>
      {children}
    </div>
  );
}

function Settings({ tab, session, notice, open, change }: {
  tab: AccountTab; session: Session | null; notice: string;
  open: (entry: Entry) => void; change: (tab: AccountTab) => void;
}) {
  const user = session?.user;
  const account = tab === "Account";
  const enabled = user?.twoFactorEnabled;
  function action(kind: Entry["kind"], label: string) {
    return <button type="button" className="action secondary" onClick={() => open({ kind })}>{label}</button>;
  }

  return (
    <div className="account-settings">
      <p>{account ? "Manage your profile and sign-in preferences." : "Protect your account and manage recovery options."}</p>
      {notice && <p role="status">{notice}</p>}
      {!user ? (
        <>
          <div className="account-group">
            <Row icon="person" label="Local profile" detail="Sign in to manage your optional account.">
              {action("signin", "Sign in")}
            </Row>
          </div>
          <p>Already signed in on this browser? <Link onClick={() => open({ kind: "restore" })}>Resume a session</Link></p>
        </>
      ) : account ? (
        <>
          <div className="account-profile">
            <Landscape active />
            <span aria-hidden="true">{Array.from(user.name)[0]?.toUpperCase()}</span>
            <div>
              <strong><bdi>{user.name}</bdi></strong>
              <p><bdi>{user.email}</bdi></p>
            </div>
          </div>
          <div className="account-group">
            <Row icon="person" label="Display name" detail={<bdi>{user.name}</bdi>}>
              {action("name", "Edit name")}
            </Row>
            <Row icon="mail" label="Email address" detail={<bdi>{user.email}</bdi>}>
              <span className="account-badge">{user.emailVerified ? <><Icon name="check" /> Verified</> : "Unverified"}</span>
            </Row>
            <Row icon="shield" label="Sign-in security" detail={enabled ? "Two-factor authentication is on." : "Two-factor authentication is off."}>
              <Link onClick={() => change("Security")}>Manage</Link>
            </Row>
          </div>
          <div className="account-group">
            <Row icon="exit" label="Sign out" detail="Keep paired devices and local preferences.">
              {action("signout", "Sign out")}
            </Row>
          </div>
        </>
      ) : (
        <>
          <div className="account-group">
            <Row icon="lock" label="Password" detail="Reset your password by email.">
              {action("forgot", "Reset password")}
            </Row>
          </div>
          <h3>Two-factor authentication</h3>
          <div className="account-group">
            <Row icon="phone" label="Authenticator app" detail={enabled
              ? "A code is required when you sign in."
              : "Require a code in addition to your password."}>
              {enabled ? <span className="account-badge"><Icon name="check" /> Enabled</span> : action("enable", "Set up 2FA")}
            </Row>
            {enabled && (
              <>
                <Row icon="key" label="Recovery codes" detail="Generate a fresh set if you’ve used or misplaced a code.">
                  {action("replace", "Replace codes")}
                </Row>
                <Row icon="shield" label="Turn off two-factor authentication" detail="Remove the extra sign-in step.">
                  <Link onClick={() => open({ kind: "disable" })}>Turn off</Link>
                </Row>
              </>
            )}
          </div>
        </>
      )}
      <p className="account-note"><SymbolIcon name="shield" /> {user
        ? "Signing in never grants desktop access. Approve sharing on the gaming PC each time."
        : "Pairing and device settings are available without signing in."}</p>
    </div>
  );
}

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
    return () => { channel.current = null; active.close(); };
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
    <Flow start={route.start} session={session} changed={changed}
      done={(next, message = "") => {
        if (next !== session) changed(next);
        setNotice(message);
        setRoute(null);
      }} />
  );
  if (route?.from === null) return flow;

  return (
    <AccountSections.Provider value={{
      flow, initial,
      content: (tab, change) => (
        <Settings tab={tab} session={session} notice={notice} change={change}
          open={(start) => {
            setInitial(tab);
            setRoute({ start, from: tab });
          }} />
      ),
    }}>
      {children}
    </AccountSections.Provider>
  );
}
