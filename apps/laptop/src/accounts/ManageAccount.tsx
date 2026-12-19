import { useState, type ReactNode } from "react";
import { QRCodeSVG } from "qrcode.react";
import { AccountLink, AccountField, CodeForm, Form, SymbolIcon } from "./Controls";
import { enable, replaceCodes, submit, verifyCode, type Session, type Setup } from "./api";
import { Button } from "../ui/Button";
import { Frame } from "./Frame";
import type { FlowActions } from "./Flow";

export type ManageStep =
  | { kind: "name" | "signout" | "enable" | "replace" | "disable" | "enabled" }
  | { kind: "scan" | "manual" | "confirm"; setup: Setup }
  | { kind: "codes"; codes: string[]; replaced: boolean };

type ManageProps = FlowActions & {
  page: ManageStep;
  session: Session;
  cancel: ReactNode;
  close: () => void;
};

const codePanel = "rounded-xl bg-panel p-4 text-center text-base/[1.7]";

function Codes({ codes, finish }: { codes: string[]; finish: () => void }) {
  const [saved, setSaved] = useState(false);
  const [status, setStatus] = useState("");
  return (
    <>
      <ul
        className={`${codePanel} grid grid-cols-[repeat(auto-fit,minmax(min(150px,100%),1fr))] gap-x-3 gap-y-1`}
        aria-label="Recovery codes"
      >
        {codes.map((code) => (
          <li key={code}>
            <code className="select-all">{code}</code>
          </li>
        ))}
      </ul>
      <AccountLink
        onClick={async () => {
          try {
            await navigator.clipboard.writeText(codes.join("\n"));
            setStatus("Copied. Clear your clipboard after saving.");
          } catch {
            setStatus("Copy unavailable. Select the codes and copy them manually.");
          }
        }}
      >
        Copy codes
      </AccountLink>
      {status && (
        <p className="leading-[1.56] text-muted" role="status">
          {status}
        </p>
      )}
      <label className="flex cursor-pointer items-center gap-2.5 has-focus-visible:outline-3 has-focus-visible:outline-offset-3 has-focus-visible:outline-focus">
        <input
          className="size-4.75 accent-accent"
          type="checkbox"
          checked={saved}
          onChange={(event) => setSaved(event.target.checked)}
        />
        I’ve saved my recovery codes
      </label>
      <Button size="account" disabled={!saved} onClick={finish}>
        Finish
      </Button>
    </>
  );
}

const securityPrompts = {
  enable: {
    title: "Set up two-factor authentication",
    text: "Confirm your password to link an authenticator app. Setup expires in 10 minutes.",
    action: "Continue",
  },
  replace: {
    title: "Replace recovery codes?",
    text: "All existing recovery codes will stop working immediately. Confirm your password to generate a new set.",
    action: "Replace codes",
  },
  disable: {
    title: "Turn off two-factor authentication?",
    text: "You’ll only need your password to sign in. Existing authenticator and recovery codes will stop working. Confirm your password to continue.",
    action: "Turn off 2FA",
  },
} as const;

export function ManageAccount(props: ManageProps) {
  const { page, session, cancel, go, fail, done } = props;
  const { kind } = page;
  const { user } = session;
  const userId = user.id;
  switch (page.kind) {
    case "name":
      return (
        <Frame icon="person" title="Edit display name" text="Change how your name appears on this account.">
          <Form
            action="Save changes"
            fail={fail}
            send={async (get, signal) => {
              const name = get("name");
              await submit("update-user", signal, { userId, name });
              done({ ...session, user: { ...user, name } }, "Display name saved.");
            }}
          >
            <AccountField field="name" initial={user.name} />
          </Form>
          {cancel}
        </Frame>
      );
    case "signout":
      return (
        <Frame icon="exit" title="Sign out?" text="End the current browser session.">
          <Form
            action="Sign out"
            fail={fail}
            send={async (_, signal) => {
              await submit("sign-out", signal, { userId });
              done(null, "Signed out.");
            }}
          />
          {cancel}
        </Frame>
      );
    case "enable":
    case "replace":
    case "disable": {
      const setup = kind === "enable";
      const replace = kind === "replace";
      return (
        <Frame icon="shield" title={securityPrompts[page.kind].title} text={securityPrompts[page.kind].text}>
          <Form
            action={securityPrompts[page.kind].action}
            fail={fail}
            send={async (get, signal) => {
              const password = get("password");
              if (setup) {
                go({ kind: "scan", setup: await enable(signal, userId, password) });
              } else if (replace) {
                go({ kind: "codes", codes: await replaceCodes(signal, userId, password), replaced: true });
              } else {
                await submit("two-factor/disable", signal, { userId, password });
                done(
                  { ...session, user: { ...user, twoFactorEnabled: false } },
                  "Two-factor authentication turned off.",
                );
              }
            }}
          >
            <AccountField field="password" />
          </Form>
          {cancel}
        </Frame>
      );
    }
    default:
      return <ManageSetup {...props} />;
  }
}

function ManageSetup({ page, session, close, go, fail, done, changed }: ManageProps) {
  const { kind } = page;
  const { user } = session;
  const userId = user.id;
  switch (page.kind) {
    case "scan":
    case "manual": {
      const { setup } = page;
      const manual = kind === "manual";
      return (
        <Frame
          icon="scan"
          title={manual ? "Manual setup" : "Link your authenticator"}
          text={
            manual
              ? "Add Stream I/O to your authenticator. Choose a time-based key with six digits and a 30-second interval. Keep this key private."
              : "In your authenticator app, add an account and scan this QR code. Keep the image private."
          }
        >
          {manual ? (
            <code className={`${codePanel} select-all`}>
              {new URL(setup.totpURI).searchParams.get("secret")}
            </code>
          ) : (
            <QRCodeSVG
              className="h-auto w-full max-w-55 justify-self-center rounded-[10px] forced-color-adjust-none"
              role="img"
              aria-label="Authenticator setup QR code"
              value={setup.totpURI}
              level="M"
              size={220}
              marginSize={4}
            />
          )}
          <AccountLink onClick={() => go({ kind: manual ? "scan" : "manual", setup })}>
            {manual ? "Show QR code" : "Enter a setup key"}
          </AccountLink>
          <Button
            size="account"
            onClick={() => go({ kind: "confirm", setup })}
            trailing={<SymbolIcon name="arrow" />}
          >
            Continue
          </Button>
          <AccountLink onClick={close}>Cancel setup</AccountLink>
        </Frame>
      );
    }
    case "confirm": {
      const { setup } = page;
      return (
        <Frame
          icon="phone"
          title="Confirm your app"
          text={
            <>
              Enter the six-digit code from your authenticator app for <bdi>{user.email}</bdi>.
            </>
          }
        >
          <CodeForm
            field="otp"
            action="Enable 2FA"
            fail={fail}
            send={async (code, signal) => {
              const active = await verifyCode(signal, code, false, userId);
              changed(active);
              go({ kind: "codes", codes: setup.backupCodes, replaced: false });
            }}
          />
          <AccountLink onClick={() => go({ kind: "scan", setup })}>Back to setup</AccountLink>
          <AccountLink onClick={close}>Cancel setup</AccountLink>
        </Frame>
      );
    }
    case "codes": {
      const { codes, replaced } = page;
      return (
        <Frame
          icon="key"
          title="Save recovery codes"
          text="Store these codes somewhere safe. They’re shown only once. Each can replace your authenticator for one sign-in."
        >
          <Codes
            codes={codes}
            finish={() => (replaced ? done(session, "Recovery codes replaced.") : go({ kind: "enabled" }))}
          />
        </Frame>
      );
    }
    case "enabled":
      return (
        <Frame
          icon="shield"
          title="Two-factor is on"
          text="Next time you sign in, you’ll also need a fresh code from your authenticator app or one of your recovery codes."
        >
          <Button size="account" onClick={close}>
            Return to Security
          </Button>
        </Frame>
      );
    default:
      return null;
  }
}
