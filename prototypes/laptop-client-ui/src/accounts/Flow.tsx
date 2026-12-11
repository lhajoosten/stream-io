import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { QRCodeSVG } from "qrcode.react";
import { Icon } from "../Icon";
import { Landscape } from "../Landscape";
import { ThemePicker } from "../ThemePicker";
import { AccountError, enable, replaceCodes, restore, signIn, submit, verifyCode, type Session, type Setup } from "./api";
import { Field, Form, FormProgress, Link, SymbolIcon, type SymbolName } from "./Controls";

export type Entry = { kind: "landing" | "signin" | "forgot" | "restore" | "name" | "signout" | "enable" | "replace" | "disable" };

type Step = { kind: Exclude<Entry["kind"], "landing"> }
  | { kind: "verify" | "reset"; token: string }
  | { kind: "signup" | "email" | "resend" | "resetmail" | "expired" | "verified" | "updated" }
  | { kind: "otp" | "backup" | "lost" | "enabled" }
  | { kind: "scan" | "manual" | "confirm"; setup: Setup }
  | { kind: "codes"; codes: string[]; replaced: boolean };

type Props = {
  start: Entry;
  session: Session | null;
  done: (session: Session | null, message?: string) => void;
  changed: (session: Session | null) => void;
};

function Frame({ title, text, icon, children }: {
  title: string; text: ReactNode; icon?: SymbolName; children: ReactNode;
}) {
  const heading = useRef<HTMLHeadingElement>(null);
  const [busy, setBusy] = useState(false);
  useLayoutEffect(() => {
    heading.current?.focus({ preventScroll: true });
    window.scrollTo(0, 0);
  }, []);
  return (
    <section className="account-body" aria-labelledby="account-title">
      <div>
        {icon && <span className="account-symbol"><SymbolIcon name={icon} /></span>}
        <h1 id="account-title" ref={heading} tabIndex={-1}>{title}</h1>
        <p>{text}</p>
      </div>
      <FormProgress.Provider value={setBusy}>
        {/* Do not offer cancellation of a mutation that has already reached the server. */}
        <fieldset className="account-actions" disabled={busy}>{children}</fieldset>
      </FormProgress.Provider>
    </section>
  );
}

function Codes({ codes, finish }: { codes: string[]; finish: () => void }) {
  const [saved, setSaved] = useState(false);
  const [status, setStatus] = useState("");
  return (
    <>
      <ul className="account-codes" aria-label="Recovery codes">
        {codes.map((code) => <li key={code}><code>{code}</code></li>)}
      </ul>
      <Link onClick={async () => {
        try {
          await navigator.clipboard.writeText(codes.join("\n"));
          setStatus("Copied. Clear your clipboard after saving.");
        } catch {
          setStatus("Copy unavailable. Select the codes and copy them manually.");
        }
      }}>Copy codes</Link>
      {status && <p role="status">{status}</p>}
      <label className="account-check">
        <input type="checkbox" checked={saved} onChange={(event) => setSaved(event.target.checked)} />
        I’ve saved my recovery codes
      </label>
      <button type="button" className="action" disabled={!saved} onClick={finish}>Finish</button>
    </>
  );
}

function firstStep({ kind }: Entry): Step {
  if (kind !== "landing") return { kind };
  const fragment = new URLSearchParams(location.hash.slice(1));
  for (const key of ["verify", "reset"] as const) {
    const token = fragment.get(key);
    if (token && token.length <= 4096) return { kind: key, token };
    if (token !== null) return { kind: key === "verify" ? "resend" : "expired" };
  }
  return { kind: "signin" };
}

export function Flow({ start, session, done, changed }: Props) {
  const user = session?.user;
  const [page, go] = useState<Step>(() => firstStep(start));
  useLayoutEffect(() => {
    if (location.hash || location.search) history.replaceState(null, "", "/");
  }, []);
  const [email, setEmail] = useState(user?.email ?? "");
  const [resent, setResent] = useState(false);
  const { kind } = page;
  const close = () => done(session);
  const back = <Link onClick={() => go({ kind: "signin" })}>Back to sign in</Link>;
  const cancel = <Link onClick={close}>Cancel</Link>;
  const local = <button type="button" className="action secondary" onClick={close}>
    <Icon name="laptop" /> Continue locally
  </button>;

  function fail(code: string) {
    if (code === "UNAUTHORIZED" && session) {
      done(null, "Your session changed or expired. Sign in again.");
    } else if (code === "EMAIL_NOT_VERIFIED") {
      go({ kind: "email" });
    } else if (code === "INVALID_TOKEN" || code === "TOKEN_EXPIRED") {
      go({ kind: kind === "verify" ? "resend" : "expired" });
    } else {
      return false;
    }
    return true;
  }

  function content() {
    switch (page.kind) {
      case "signin":
        return (
          <Frame title="Welcome back" text="Sign in to Stream I/O or play locally without an account.">
            <Form action="Sign in" fail={fail} send={async (get, signal) => {
              const address = get("email");
              setEmail(address);
              const active = await signIn(signal, address, get("password"));
              if (active) done(active);
              else {
                changed(null);
                go({ kind: "otp" });
              }
            }}>
              <Field field="email" initial={email} />
              <Field field="password" action={<Link onClick={() => go({ kind: "forgot" })}>Forgot password?</Link>} />
            </Form>
            <div className="account-or">or</div>
            {local}
            <p className="account-center">New to Stream I/O? <Link onClick={() => go({ kind: "signup" })}>Create an account</Link></p>
          </Frame>
        );
      case "restore":
        return (
          <Frame icon="person" title="Resume a session" text="Check this browser for an active account session on this server.">
            <Form action="Check session" fail={fail} send={async (_, signal) => done(await restore(signal))} />
            <Link onClick={() => go({ kind: "signin" })}>Sign in</Link>
            {cancel}
          </Frame>
        );
      case "signup":
        return (
          <Frame title="Create an account" text="The server owner stores your name, email and sign-in details. Verify your email to use your profile across devices. Pairing stays local.">
            <Form action="Create account" fail={fail} send={async (get, signal) => {
              const address = get("email");
              await submit("sign-up/email", signal, { name: get("name"), email: address, password: get("create") });
              setEmail(address);
              setResent(false);
              go({ kind: "email" });
            }}>
              <Field field="name" />
              <Field field="email" initial={email} />
              <Field field="create" />
            </Form>
            {back}
          </Frame>
        );
      case "email":
      case "resend":
        return (
          <Frame icon="mail" title={kind === "email" ? "Check your email" : "Verification link expired"}
            text={kind === "email"
              ? <>Use the verification link for <bdi>{email}</bdi> within an hour. If your email is already verified, return to sign in.</>
              : "This link expired or is invalid. Request a new email to verify your account."}>
            <Form action="Resend email" fail={fail} send={async (get, signal) => {
              const address = email || get("email");
              await submit("send-verification-email", signal, { email: address });
              setEmail(address);
              setResent(true);
              go({ kind: "email" });
            }}>
              {!email && <Field field="email" />}
            </Form>
            {resent && <p role="status">If verification is needed, look for a new link in your inbox.</p>}
            {back}
          </Frame>
        );
      case "verify": {
        const { token } = page;
        return (
          <Frame icon="mail" title="Verify your email" text="Confirm that you requested this Stream I/O account. Only continue if you recognize the request.">
            <Form action="Verify email" fail={fail} send={async (_, signal) => {
              await submit("verify-email", signal, { token });
              go({ kind: "verified" });
            }} />
            {back}
          </Frame>
        );
      }
      case "verified":
        return <Frame icon="shield" title="Email verified" text="You can now sign in with your password.">{back}</Frame>;
      case "forgot":
        return (
          <Frame icon="mail" title="Forgot password?" text="Request a reset link by email. You’ll still need your second factor if it’s enabled.">
            <Form action="Send reset link" fail={fail} send={async (get, signal) => {
              const address = get("email");
              await submit("request-password-reset", signal, { email: address });
              setEmail(address);
              go({ kind: "resetmail" });
            }}>
              <Field field="email" initial={email} />
            </Form>
            {session ? cancel : back}
          </Frame>
        );
      case "resetmail":
        return (
          <Frame icon="mail" title="Check your email" text={<>If an account exists for <bdi>{email}</bdi>, look for a password reset link. It expires in 15 minutes.</>}>
            <Link onClick={() => go({ kind: "forgot" })}>Request another link</Link>
            {session ? <Link onClick={close}>Return to Security</Link> : back}
          </Frame>
        );
      case "expired":
        return (
          <Frame icon="lock" title="Reset link expired" text="This password reset link is invalid, expired or already used.">
            <button type="button" className="action" onClick={() => go({ kind: "forgot" })}>Request another link</button>
            {back}
          </Frame>
        );
      case "reset": {
        const { token } = page;
        return (
          <Frame icon="lock" title="Choose a new password" text="Resetting signs you out on all devices. Two-factor authentication stays as it is.">
            <Form action="Reset password" fail={fail} send={async (get, signal) => {
              const newPassword = get("next");
              if (newPassword !== get("confirm")) throw new AccountError("PASSWORD_MISMATCH");
              await submit("reset-password", signal, { token, newPassword });
              changed(null);
              go({ kind: "updated" });
            }}>
              <Field field="next" />
              <Field field="confirm" />
            </Form>
            {back}
          </Frame>
        );
      }
      case "updated":
        return <Frame icon="shield" title="Password updated" text="Sign in again with your new password and any required second factor.">{back}</Frame>;
      case "otp":
      case "backup": {
        const backup = kind === "backup";
        return (
          <Frame icon={backup ? "key" : "phone"} title={backup ? "Use a recovery code" : "Two-factor verification"}
            text={backup ? "Enter one unused recovery code, including the hyphen. Each code works once."
              : <>Enter a fresh six-digit code from your authenticator app for <bdi>{email}</bdi>. Codes change every 30 seconds.</>}>
            <Form action="Verify and sign in" fail={fail} send={async (get, signal) => {
              done(await verifyCode(signal, get(backup ? "backup" : "otp"), backup));
            }}>
              <Field field={backup ? "backup" : "otp"} />
            </Form>
            <Link onClick={() => go({ kind: backup ? "otp" : "backup" })}>{backup ? "Use my authenticator" : "Use a recovery code"}</Link>
            {backup && <Link onClick={() => go({ kind: "lost" })}>I don’t have either method</Link>}
            {back}
          </Frame>
        );
      }
      case "lost":
        return (
          <Frame icon="lock" title="Sign-in is blocked" text="You need your authenticator or an unused recovery code. A password reset won’t remove this step. You can still play locally with your existing pairings and approvals.">
            {local}
            {back}
          </Frame>
        );
    }

    if (!session || !user) return <Frame title="Session expired" text="Sign in again to make changes.">{back}</Frame>;
    const userId = user.id;
    switch (page.kind) {
      case "name":
        return (
          <Frame icon="person" title="Edit display name" text="Change how your name appears on this account. Your device name stays the same.">
            <Form action="Save changes" fail={fail} send={async (get, signal) => {
              const name = get("name");
              await submit("update-user", signal, { userId, name });
              done({ ...session, user: { ...user, name } }, "Display name saved.");
            }}>
              <Field field="name" initial={user.name} />
            </Form>
            {cancel}
          </Frame>
        );
      case "signout":
        return (
          <Frame icon="exit" title="Sign out?" text="Remove this account from the current browser session. Your paired devices, theme and local preferences stay here.">
            <Form action="Sign out" fail={fail} send={async (_, signal) => {
              await submit("sign-out", signal, { userId });
              done(null, "Signed out. Your local settings are unchanged.");
            }} />
            {cancel}
          </Frame>
        );
      case "enable":
      case "replace":
      case "disable": {
        const setup = kind === "enable";
        const replace = kind === "replace";
        return (
          <Frame icon="shield" title={setup ? "Set up two-factor authentication" : replace ? "Replace recovery codes?" : "Turn off two-factor authentication?"}
            text={setup ? "Confirm your password to link an authenticator app. Setup expires in 10 minutes."
              : replace ? "All existing recovery codes will stop working immediately. Confirm your password to generate a new set."
              : "You’ll only need your password to sign in. Existing authenticator and recovery codes will stop working. Confirm your password to continue."}>
            <Form action={setup ? "Continue" : replace ? "Replace codes" : "Turn off 2FA"} fail={fail}
              send={async (get, signal) => {
                const password = get("password");
                if (setup) {
                  go({ kind: "scan", setup: await enable(signal, userId, password) });
                } else if (replace) {
                  go({ kind: "codes", codes: await replaceCodes(signal, userId, password), replaced: true });
                } else {
                  await submit("two-factor/disable", signal, { userId, password });
                  done({ ...session, user: { ...user, twoFactorEnabled: false } }, "Two-factor authentication turned off.");
                }
              }}>
              <Field field="password" />
            </Form>
            {cancel}
          </Frame>
        );
      }
      case "scan":
      case "manual": {
        const { setup } = page;
        const manual = kind === "manual";
        return (
          <Frame icon="scan" title={manual ? "Manual setup" : "Link your authenticator"}
            text={manual
              ? "Add Stream I/O to your authenticator. Choose a time-based key with six digits and a 30-second interval. Keep this key private."
              : "In your authenticator app, add an account and scan this QR code. Keep the image private."}>
            {manual
              ? <code className="account-key">{new URL(setup.totpURI).searchParams.get("secret")}</code>
              : <QRCodeSVG className="account-qr" role="img" aria-label="Authenticator setup QR code" value={setup.totpURI} level="M" size={220} marginSize={4} />}
            <Link onClick={() => go({ kind: manual ? "scan" : "manual", setup })}>{manual ? "Show QR code" : "Enter a setup key"}</Link>
            <button type="button" className="action" onClick={() => go({ kind: "confirm", setup })}>Continue <SymbolIcon name="arrow" /></button>
            <Link onClick={close}>Cancel setup</Link>
          </Frame>
        );
      }
      case "confirm": {
        const { setup } = page;
        return (
          <Frame icon="phone" title="Confirm your app" text={<>Enter the six-digit code from your authenticator app for <bdi>{user.email}</bdi>.</>}>
            <Form action="Enable 2FA" fail={fail} send={async (get, signal) => {
              const active = await verifyCode(signal, get("otp"), false, userId);
              changed(active);
              go({ kind: "codes", codes: setup.backupCodes, replaced: false });
            }}>
              <Field field="otp" />
            </Form>
            <Link onClick={() => go({ kind: "scan", setup })}>Back to setup</Link>
            <Link onClick={close}>Cancel setup</Link>
          </Frame>
        );
      }
      case "codes": {
        const { codes, replaced } = page;
        return (
          <Frame icon="key" title="Save recovery codes" text="Store these codes somewhere safe. They’re shown only once. Each can replace your authenticator for one sign-in.">
            <Codes codes={codes} finish={() => replaced ? done(session, "Recovery codes replaced.") : go({ kind: "enabled" })} />
          </Frame>
        );
      }
      case "enabled":
        return (
          <Frame icon="shield" title="Two-factor is on" text="Next time you sign in, you’ll also need a fresh code from your authenticator app or one of your recovery codes.">
            <button type="button" className="action" onClick={close}>Return to Security</button>
          </Frame>
        );
    }
  }

  return (
    <main className="account-page" onKeyDownCapture={(event) => {
      if (event.repeat && event.key === "Enter") event.preventDefault();
    }}>
      <aside className="account-art">
        <Landscape active portrait />
        <span className="brand">
          <span className="brand-mark" aria-hidden="true"><i /><i /><i /></span>
          Stream I/O
        </span>
        <div>
          <strong>Leave the desk.<br /><span>Keep the game.</span></strong>
          <p>Local game streaming for Windows</p>
        </div>
      </aside>
      <div className="account-stack">
        <header><ThemePicker disabled={false} /></header>
        <div key={kind} className="account-step">{content()}</div>
        <footer><SymbolIcon name="shield" /> Signing in never grants access to your PC.</footer>
      </div>
    </main>
  );
}
