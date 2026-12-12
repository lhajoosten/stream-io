import { useContext } from "react";
import { AccountNavigation, type AccountTab } from "../preferences/Navigation";
import { SettingRow } from "../preferences/Setting";
import { Button } from "../ui/Button";
import { Landscape } from "../Landscape";
import { Icon } from "../Icon";
import { SymbolIcon } from "./Controls";
import type { Entry } from "./Flow";
import type { Session } from "./api";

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
    <div className="account-settings grid gap-[18px]">
      <p className="-mt-2.5">
        {account
          ? "Manage your profile and sign-in preferences."
          : "Protect your account and manage recovery options."}
      </p>
      {notice && <p role="status">{notice}</p>}
      {!user ? (
        <>
          <div className="account-group">
            <SettingRow
              variant="account"
              leading={<SymbolIcon name="person" />}
              label="Local profile"
              action={
                <Button variant="secondary" onClick={() => open("signin")}>
                  Sign in
                </Button>
              }
            >
              Sign in to manage your optional account.
            </SettingRow>
          </div>
          <p>
            Already signed in on this browser?{" "}
            <Button variant="link" onClick={() => open("restore")}>
              Resume a session
            </Button>
          </p>
        </>
      ) : account ? (
        <>
          <div className="account-profile relative isolate flex min-h-[118px] items-center gap-4 overflow-hidden p-6">
            <Landscape active />
            <span
              aria-hidden="true"
              className="grid size-[54px] flex-none place-items-center rounded-full bg-accent text-[22px] font-[680] text-on-accent"
            >
              {Array.from(user.name)[0]?.toUpperCase()}
            </span>
            <div className="max-w-[calc(76%-70px)]">
              <strong>
                <bdi>{user.name}</bdi>
              </strong>
              <p>
                <bdi>{user.email}</bdi>
              </p>
            </div>
          </div>
          <div className="account-group">
            <SettingRow
              variant="account"
              leading={<SymbolIcon name="person" />}
              label="Display name"
              action={
                <Button variant="secondary" onClick={() => open("name")}>
                  Edit name
                </Button>
              }
            >
              <bdi>{user.name}</bdi>
            </SettingRow>
            <SettingRow
              variant="account"
              leading={<SymbolIcon name="mail" />}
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
              leading={<SymbolIcon name="shield" />}
              label="Sign-in security"
              action={
                <Button variant="link" onClick={() => change("Security")}>
                  Manage
                </Button>
              }
            >
              {enabled ? "Two-factor authentication is on." : "Two-factor authentication is off."}
            </SettingRow>
          </div>
          <div className="account-group">
            <SettingRow
              variant="account"
              leading={<SymbolIcon name="exit" />}
              label="Sign out"
              action={
                <Button variant="secondary" onClick={() => open("signout")}>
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
          <div className="account-group">
            <SettingRow
              variant="account"
              leading={<SymbolIcon name="lock" />}
              label="Password"
              action={
                <Button variant="secondary" onClick={() => open("forgot")}>
                  Reset password
                </Button>
              }
            >
              Reset your password by email.
            </SettingRow>
          </div>
          <h3>Two-factor authentication</h3>
          <div className="account-group">
            <SettingRow
              variant="account"
              leading={<SymbolIcon name="phone" />}
              label="Authenticator app"
              action={
                enabled ? (
                  <span className="inline-flex items-center gap-1.5 font-semibold text-accent">
                    <Icon name="check" /> Enabled
                  </span>
                ) : (
                  <Button variant="secondary" onClick={() => open("enable")}>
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
                  leading={<SymbolIcon name="key" />}
                  label="Recovery codes"
                  action={
                    <Button variant="secondary" onClick={() => open("replace")}>
                      Replace codes
                    </Button>
                  }
                >
                  Generate a fresh set if you’ve used or misplaced a code.
                </SettingRow>
                <SettingRow
                  variant="account"
                  leading={<SymbolIcon name="shield" />}
                  label="Turn off two-factor authentication"
                  action={
                    <Button variant="link" onClick={() => open("disable")}>
                      Turn off
                    </Button>
                  }
                >
                  Remove the extra sign-in step.
                </SettingRow>
              </>
            )}
          </div>
        </>
      )}
      <p className="account-note flex items-start gap-3.5 p-3.5">
        <SymbolIcon name="shield" />{" "}
        {user
          ? "Signing in never grants desktop access. Approve sharing on the gaming PC each time."
          : "Pairing and device settings are available without signing in."}
      </p>
    </div>
  );
}
