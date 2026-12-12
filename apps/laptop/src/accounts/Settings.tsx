import { useContext } from "react";
import { AccountNavigation, type AccountTab } from "../preferences/Navigation";
import { SettingRow } from "../preferences/Setting";
import { Button } from "../ui/Button";
import { Landscape } from "../Landscape";
import { Icon } from "../Icon";
import { AccountLink, SymbolIcon } from "./Controls";
import type { Entry } from "./Flow";
import type { Session } from "./api";

const panel = "rounded-[14px] border border-line";
const group = `${panel} divide-y divide-line bg-surface forced-colors:divide-[ButtonText] forced-colors:border-[ButtonText]`;
const rowIcon = "size-4.5 text-muted @max-[471px]:hidden";

export function Settings({
  session,
  notice,
  onOpen,
}: {
  session: Session | null;
  notice: string;
  onOpen: (start: Entry, from: AccountTab) => void;
}) {
  const navigation = useContext(AccountNavigation);
  if (!navigation) return null;
  const { tab, change } = navigation;
  function open(kind: Entry["kind"]) {
    onOpen({ kind }, tab);
  }
  const user = session?.user;
  const account = tab === "Account";
  const enabled = user?.twoFactorEnabled;
  return (
    <div className="grid gap-4.5">
      <p className="-mt-2.5 text-muted">
        {account
          ? "Manage your profile and sign-in preferences."
          : "Protect your account and manage recovery options."}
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
              variant="account"
              leading={<SymbolIcon className={rowIcon} name="person" />}
              label="Local profile"
              action={
                <Button size="compact" variant="secondary" onClick={() => open("signin")}>
                  Sign in
                </Button>
              }
            >
              Sign in to manage your optional account.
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
            <Landscape
              active
              className="absolute inset-y-0 right-0 -z-1 w-[55%] mask-[linear-gradient(90deg,transparent,#0002_56%,#000_88%)]"
            />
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
              variant="account"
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
              variant="account"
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
              variant="account"
              leading={<SymbolIcon className={rowIcon} name="shield" />}
              label="Sign-in security"
              action={<AccountLink onClick={() => change("Security")}>Manage</AccountLink>}
            >
              {enabled ? "Two-factor authentication is on." : "Two-factor authentication is off."}
            </SettingRow>
          </div>
          <div className={group}>
            <SettingRow
              variant="account"
              leading={<SymbolIcon className={rowIcon} name="exit" />}
              label="Sign out"
              action={
                <Button size="compact" variant="secondary" onClick={() => open("signout")}>
                  Sign out
                </Button>
              }
            >
              Keep paired devices and local preferences.
            </SettingRow>
          </div>
        </>
      ) : (
        <>
          <div className={group}>
            <SettingRow
              variant="account"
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
              variant="account"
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
                  variant="account"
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
                  variant="account"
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
      <p className={`${panel} flex items-start gap-3.5 bg-selected p-3.5 text-muted`}>
        <SymbolIcon className="size-4.5 self-center text-accent" name="shield" />{" "}
        {user
          ? "Signing in never grants desktop access. Approve sharing on the gaming PC each time."
          : "Pairing and device settings are available without signing in."}
      </p>
    </div>
  );
}
