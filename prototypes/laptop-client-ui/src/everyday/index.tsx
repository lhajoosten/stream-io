import { useContext, useLayoutEffect, useRef } from "react";
import type { useAppearance } from "../ThemePicker";
import { LastSession } from "../insights";
import { Player } from "../player";
import { AccountSections, PreferencesPanel } from "../preferences";
import { Actions } from "../ui/Actions";
import { Button } from "../ui/Button";
import { Panel } from "../ui/Panel";
import { Screen } from "../ui/Screen";
import { ConfirmRemoval, Empty, Laptop, TestChoice } from "./Home";
import { Host } from "./Host";
import { RehearsalHeader, RoleNavigation } from "./Navigation";
import { useRehearsal, type Role } from "./useRehearsal";
import { Setup } from "./Setup";
import "./everyday.css";

export type { Role } from "./useRehearsal";

const warnings = {
  blocked: "Practice data unavailable. New progress may be lost on reload.",
  invalid: "Unreadable practice pairing. Start again with Pair a PC.",
  stale: "Storage unavailable. Changes apply here only. An older practice pairing may return after reload.",
  incomplete:
    "Removal incomplete. A saved practice pairing or its quality choice may remain after reload. Restore storage access and retry removal before leaving.",
};

export function Everyday({
  role,
  setRole,
  appearance,
  onDemo,
}: {
  role: Role;
  setRole: (next: Role) => void;
  appearance: ReturnType<typeof useAppearance>;
  onDemo: () => void;
}) {
  const accounts = useContext(AccountSections);
  const home = useRef<HTMLDivElement>(null);
  const {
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
    setupControls,
    playerControls,
    laptopControls,
    hostControls,
  } = useRehearsal(role, setRole);
  const paired = pair?.step === "paired";
  const idle = session.phase === "idle";
  const ending = session.phase === "stopping" || session.phase === "uncertain";
  const removing = pair?.step === "removing";
  const incomplete = issue === "incomplete";
  const player = screen === "play" || screen === "test";
  useLayoutEffect(() => {
    const section = home.current;
    const target = section?.querySelector<HTMLElement>("[data-ep-focus]") ?? section?.querySelector("h1");
    if (target) {
      if (target.tagName === "H1") target.tabIndex = -1;
      target.focus();
      if (target.tagName === "H1") window.scrollTo(0, 0);
    }
  }, [screen, role, pair?.step, session.phase, incomplete]);

  // Keep the rehearsal mounted, including unsaved preferences and the current role.
  if (accounts?.flow) return accounts.flow;

  const title = ending
    ? session.phase === "uncertain"
      ? "Cleanup unconfirmed"
      : "Stopping session…"
    : removing
      ? "Finish removing this PC"
      : screen === "done"
        ? "Practice pairing complete"
        : session.phase === "connecting"
          ? `Connecting to ${pair?.pc}…`
          : session.phase === "requested"
            ? role === "host"
              ? `Request from ${pair?.laptop}`
              : `Waiting for ${pair?.pc} to approve`
            : role === "host"
              ? "Gaming PC control center"
              : "Everyday play";

  const notices = (
    <>
      {appearance.temporary && (
        <p className="ep-banner" role="status">
          Theme couldn’t be saved and may reset on reload.
        </p>
      )}
      {issue && (
        <p className="ep-banner" role="alert">
          {warnings[issue]}
        </p>
      )}
    </>
  );
  const header = (
    <>
      <RehearsalHeader role={role} />
      <p className="ep-banner">
        {accounts
          ? "Play is simulated · Accounts are optional · No capture or remote control"
          : "Local rehearsal only · Fictional devices · No network, capture or remote control"}
      </p>
      {notices}
    </>
  );
  return (
    <Screen header={screen === "play" ? undefined : header}>
      {screen === "preferences" ? (
        <PreferencesPanel
          role={role}
          prefs={role === "host" ? host : laptop}
          paired={paired}
          onBack={() => go("home", role)}
        />
      ) : screen === "last" ? (
        <LastSession insights={insights} onBack={() => go("home", "laptop")} />
      ) : player ? (
        <Player
          kind={screen === "play" ? "play" : "test"}
          header={screen === "play" ? header : undefined}
          notices={notices}
          prefs={laptop}
          insights={insights}
          {...playerControls}
          onAbandon={onDemo}
        />
      ) : (
        <div
          className="ep"
          ref={home}
          onClickCapture={(event) => {
            if (event.detail > 1 && event.target instanceof Element && event.target.closest("button"))
              event.stopPropagation();
          }}
        >
          {controls && (
            <RoleNavigation role={role} onSwitch={(next) => go("home", next)}>
              {idle && (
                <div data-slot="navigation-actions" className="flex flex-wrap items-center gap-1">
                  {role === "laptop" && insights.hasSummary && (
                    <Button variant="link" className="ep-link" onClick={() => go("last", role)}>
                      Last session
                    </Button>
                  )}
                  <Button variant="link" className="ep-link" onClick={() => go("preferences", role)}>
                    Preferences
                  </Button>
                  {(paired || role === "host") && (
                    <Button variant="link" className="ep-link" onClick={onDemo}>
                      Offline demo
                    </Button>
                  )}
                </div>
              )}
            </RoleNavigation>
          )}
          {screen === "setup" &&
          pair &&
          pair.step !== "paired" &&
          pair.step !== "changed" &&
          pair.step !== "removing" ? (
            <Setup
              key={pair.step}
              pair={pair}
              step={pair.step}
              {...setupControls}
              demo={onDemo}
              waiting={pair.step === "checkLaptop" && role === "laptop"}
            />
          ) : (
            <>
              <div className="ep-title">
                <h1>{incomplete && !ending ? "Couldn’t remove the practice pairing" : title}</h1>
                <p role="status">{notice}</p>
              </div>
              {ending ? (
                <Panel className="ep-panel">
                  <h2>{session.reason === "lost" ? "Display removed" : "Sharing off"}</h2>
                  <p>
                    Picture cleared, audio stopped and input released. Waiting for the session to close before
                    another connection.
                  </p>
                  {session.phase === "uncertain" && (
                    <Actions className="ep-actions">
                      <Button data-ep-focus onClick={retryCleanup}>
                        Retry cleanup
                      </Button>
                      <Button variant="secondary" onClick={onDemo}>
                        Exit simulation
                      </Button>
                    </Actions>
                  )}
                </Panel>
              ) : incomplete ? (
                <Panel className="ep-panel">
                  <p>Sharing, audio and input are off. You can’t connect here until removal is resolved.</p>
                  <Button data-ep-focus onClick={retryRemoval}>
                    Retry removal
                  </Button>
                </Panel>
              ) : removing ? (
                <Panel className="ep-panel">
                  <p>Removal was interrupted. The local rehearsal has ended. This PC cannot connect.</p>
                  <Button onClick={() => stop("forget")}>Finish removal</Button>
                </Panel>
              ) : screen === "done" ? (
                <TestChoice done test={test} home={() => go("home", "laptop")} />
              ) : !paired ? (
                <Empty pair={pair} host={role === "host"} start={start} demo={onDemo} />
              ) : role === "host" ? (
                <Host pair={pair} session={session} {...hostControls} />
              ) : (
                <Laptop
                  key={session.phase}
                  pair={pair}
                  prefs={laptop}
                  session={session}
                  {...laptopControls}
                />
              )}
            </>
          )}
          {dialog && (
            <ConfirmRemoval
              action={dialog}
              active={!idle}
              cancel={() => setDialog(null)}
              confirm={() => stop(dialog)}
            />
          )}
        </div>
      )}
    </Screen>
  );
}
