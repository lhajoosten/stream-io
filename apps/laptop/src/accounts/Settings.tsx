import { useLayoutEffect, useRef, type ReactNode } from "react";
import { Button } from "../ui/Button";
import { Landscape } from "../Landscape";
import { Icon } from "../Icon";
import { ThemePicker } from "../ThemePicker";
import { Panel } from "../ui/Panel";
import { Brand, Screen } from "../ui/Screen";
import { AccountLink, SymbolIcon } from "./Controls";
import type { Entry } from "./Flow";
import type { Session } from "./api";

const panel = "rounded-[14px] border border-line";
const group = `${panel} divide-y divide-line bg-surface forced-colors:divide-[ButtonText] forced-colors:border-[ButtonText]`;
const rowIcon = "size-4.5 text-muted @max-[471px]:hidden";

const tabs = ["Account", "Security"] as const;
export type AccountTab = (typeof tabs)[number];

function SettingRow({
  leading,
  label,
  action,
  children,
}: {
  leading: ReactNode;
  label: string;
  action: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className="flex flex-wrap items-center gap-3.5 p-4.5" data-slot="setting-row">
      {leading}
      <div className="flex-[1_1_160px]" data-slot="description">
        <strong className="text-[15px] font-semibold">{label}</strong>
        <p className="mt-1 text-muted">{children}</p>
      </div>
      {action}
    </div>
  );
}

function Navigation({ tab, onTab }: { tab: AccountTab; onTab: (tab: AccountTab) => void }) {
  const buttons = useRef<HTMLDivElement>(null);
  return (
    <>
      <div
        ref={buttons}
        role="tablist"
        aria-label="Account settings"
        aria-orientation="vertical"
        className="grid content-start gap-1 self-start rounded-2xl border border-line bg-panel p-2.5 @max-[521px]/entry:hidden forced-colors:border-[CanvasText]"
        onKeyDown={(event) => {
          const index = tabs.indexOf(tab);
          const next = {
            ArrowDown: (index + 1) % tabs.length,
            ArrowUp: (index + tabs.length - 1) % tabs.length,
            Home: 0,
            End: tabs.length - 1,
          }[event.key];
          const target = next === undefined ? undefined : tabs[next];
          if (!target) return;
          event.preventDefault();
          onTab(target);
          buttons.current?.querySelector<HTMLButtonElement>(`#settings-${target}`)?.focus();
        }}
      >
        {tabs.map((name) => (
          <button
            className="flex min-h-11.5 items-center gap-3 rounded-lg border border-transparent px-3.5 py-2.5 font-semibold text-muted hover:bg-surface hover:text-foreground aria-selected:border-rim aria-selected:bg-selected aria-selected:text-accent forced-colors:aria-selected:border-2 forced-colors:aria-selected:border-[Highlight]"
            type="button"
            key={name}
            id={`settings-${name}`}
            role="tab"
            aria-controls="settings-panel"
            aria-selected={tab === name}
            tabIndex={tab === name ? 0 : -1}
            onClick={() => onTab(name)}
          >
            <SymbolIcon name={name === "Account" ? "person" : "shield"} />
            {name}
          </button>
        ))}
      </div>
      <select
        aria-label="Account settings section"
        className="hidden min-h-11.5 rounded-lg border border-line bg-panel p-2.5 font-semibold text-foreground focus-visible:outline-3 focus-visible:outline-offset-3 focus-visible:outline-focus @max-[521px]/entry:block"
        value={tab}
        onChange={(event) => onTab(event.target.value === "Security" ? "Security" : "Account")}
      >
        {tabs.map((name) => (
          <option key={name}>{name}</option>
        ))}
      </select>
    </>
  );
}

export function Settings({
  session,
  notice,
  tab,
  onTab,
  onOpen,
}: {
  session: Session | null;
  notice: string;
  tab: AccountTab;
  onTab: (tab: AccountTab) => void;
  onOpen: (start: Entry) => void;
}) {
  const heading = useRef<HTMLHeadingElement>(null);
  useLayoutEffect(() => {
    heading.current?.focus({ preventScroll: true });
    window.scrollTo(0, 0);
  }, []);
  function open(kind: Entry["kind"]) {
    onOpen({ kind });
  }
  const user = session?.user;
  const account = tab === "Account";
  const enabled = user?.twoFactorEnabled;
  return (
    <Screen className="max-w-[900px] text-sm leading-normal">
      <header className="flex min-h-17.75 flex-wrap items-center justify-between gap-2 border-b border-line">
        <Brand />
        <ThemePicker />
      </header>
      <h1 className="my-5 text-2xl font-bold tracking-tight outline-none" ref={heading} tabIndex={-1}>
        Account settings
      </h1>
      <div className="grid gap-5 @min-[521px]/entry:grid-cols-[minmax(150px,1fr)_3fr]">
        <Navigation tab={tab} onTab={onTab} />
        <Panel
          id="settings-panel"
          role="tabpanel"
          aria-labelledby="settings-heading"
          tabIndex={0}
          className="grid gap-4.5 p-[clamp(18px,2.5vw,32px)] @container"
          header={
            <h2 className="text-xl font-bold tracking-tight" id="settings-heading">
              {tab}
            </h2>
          }
        >
          <p className="-mt-2.5 text-muted">
            {account ? "Manage your profile." : "Manage your password and recovery options."}
          </p>
          {notice && (
            <p className="text-muted" role="status">
              {notice}
            </p>
          )}
          {!user ? (
            <>
              <div className={group}>
                <SettingRow
                  leading={<SymbolIcon className={rowIcon} name="person" />}
                  label="Signed out"
                  action={
                    <Button size="compact" variant="secondary" onClick={() => open("signin")}>
                      Sign in
                    </Button>
                  }
                >
                  Sign in to manage your profile and security settings.
                </SettingRow>
              </div>
              <p className="text-muted">
                Already signed in on this browser?{" "}
                <AccountLink onClick={() => open("restore")}>Resume a session</AccountLink>
              </p>
            </>
          ) : account ? (
            <>
              <div
                className={`${panel} relative isolate flex min-h-29.5 items-center gap-4 overflow-hidden bg-surface p-6 @max-[471px]:p-4`}
              >
                <Landscape className="absolute inset-y-0 right-0 -z-1 w-[55%] mask-[linear-gradient(90deg,transparent,#0002_56%,#000_88%)]" />
                <span
                  aria-hidden="true"
                  className="grid size-13.5 flex-none @max-[471px]:size-11 place-items-center rounded-full bg-accent text-[22px] font-[680] text-on-accent"
                >
                  {Array.from(user.name)[0]?.toUpperCase()}
                </span>
                <div className="max-w-[calc(76%-70px)]">
                  <strong className="text-[22px] font-[630] tracking-tight @max-[471px]:text-lg/normal">
                    <bdi>{user.name}</bdi>
                  </strong>
                  <p className="text-muted">
                    <bdi>{user.email}</bdi>
                  </p>
                </div>
              </div>
              <div className={group}>
                <SettingRow
                  leading={<SymbolIcon className={rowIcon} name="person" />}
                  label="Display name"
                  action={
                    <Button size="compact" variant="secondary" onClick={() => open("name")}>
                      Edit name
                    </Button>
                  }
                >
                  <bdi>{user.name}</bdi>
                </SettingRow>
                <SettingRow
                  leading={<SymbolIcon className={rowIcon} name="mail" />}
                  label="Email address"
                  action={
                    <span className="inline-flex items-center gap-1.5 font-semibold text-accent">
                      {user.emailVerified ? (
                        <>
                          <Icon name="check" /> Verified
                        </>
                      ) : (
                        "Unverified"
                      )}
                    </span>
                  }
                >
                  <bdi>{user.email}</bdi>
                </SettingRow>
                <SettingRow
                  leading={<SymbolIcon className={rowIcon} name="shield" />}
                  label="Sign-in security"
                  action={
                    <AccountLink
                      onClick={() => {
                        onTab("Security");
                        const tabButton = document.getElementById("settings-Security");
                        if (tabButton?.getClientRects().length) tabButton.focus();
                        else
                          document
                            .querySelector<HTMLSelectElement>('[aria-label="Account settings section"]')
                            ?.focus();
                      }}
                    >
                      Manage
                    </AccountLink>
                  }
                >
                  {enabled ? "Two-factor authentication is on." : "Two-factor authentication is off."}
                </SettingRow>
              </div>
              <div className={group}>
                <SettingRow
                  leading={<SymbolIcon className={rowIcon} name="exit" />}
                  label="Sign out"
                  action={
                    <Button size="compact" variant="secondary" onClick={() => open("signout")}>
                      Sign out
                    </Button>
                  }
                >
                  End this browser session.
                </SettingRow>
              </div>
            </>
          ) : (
            <>
              <div className={group}>
                <SettingRow
                  leading={<SymbolIcon className={rowIcon} name="lock" />}
                  label="Password"
                  action={
                    <Button size="compact" variant="secondary" onClick={() => open("forgot")}>
                      Reset password
                    </Button>
                  }
                >
                  Reset your password by email.
                </SettingRow>
              </div>
              <h3 className="-mb-1.75 text-base/normal font-bold">Two-factor authentication</h3>
              <div className={group}>
                <SettingRow
                  leading={<SymbolIcon className={rowIcon} name="phone" />}
                  label="Authenticator app"
                  action={
                    enabled ? (
                      <span className="inline-flex items-center gap-1.5 font-semibold text-accent">
                        <Icon name="check" /> Enabled
                      </span>
                    ) : (
                      <Button size="compact" variant="secondary" onClick={() => open("enable")}>
                        Set up 2FA
                      </Button>
                    )
                  }
                >
                  {enabled
                    ? "A code is required when you sign in."
                    : "Require a code in addition to your password."}
                </SettingRow>
                {enabled && (
                  <>
                    <SettingRow
                      leading={<SymbolIcon className={rowIcon} name="key" />}
                      label="Recovery codes"
                      action={
                        <Button size="compact" variant="secondary" onClick={() => open("replace")}>
                          Replace codes
                        </Button>
                      }
                    >
                      Generate a fresh set if you’ve used or misplaced a code.
                    </SettingRow>
                    <SettingRow
                      leading={<SymbolIcon className={rowIcon} name="shield" />}
                      label="Turn off two-factor authentication"
                      action={<AccountLink onClick={() => open("disable")}>Turn off</AccountLink>}
                    >
                      Remove the extra sign-in step.
                    </SettingRow>
                  </>
                )}
              </div>
            </>
          )}
        </Panel>
      </div>
    </Screen>
  );
}
