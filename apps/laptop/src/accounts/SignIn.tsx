import type { ReactNode } from "react";
import { AccountLink, AccountField, CodeForm, Form } from "./Controls";
import { restore, signIn, submit, verifyCode } from "./api";
import { Frame } from "./Frame";
import type { FlowActions } from "./Flow";

export type SignInStep =
  | { kind: "signin" | "restore" | "signup" | "email" | "resend" | "verified" | "otp" | "backup" | "lost" }
  | { kind: "verify"; token: string };

type SignInProps = FlowActions & {
  page: SignInStep;
  email: string;
  setEmail: (value: string) => void;
  resent: boolean;
  setResent: (value: boolean) => void;
  back: ReactNode;
  cancel: ReactNode;
  settings: ReactNode;
};

export function SignIn(props: SignInProps) {
  const { page, email, setEmail, setResent, back, cancel, settings, go, fail, done, changed } = props;
  switch (page.kind) {
    case "signin":
      return (
        <Frame title="Welcome back" text="Sign in to manage your Stream I/O account.">
          <Form
            action="Sign in"
            fail={fail}
            send={async (get, signal) => {
              const address = get("email");
              setEmail(address);
              const active = await signIn(signal, address, get("password"));
              if (active) done(active);
              else {
                changed(null);
                go({ kind: "otp" });
              }
            }}
          >
            <AccountField field="email" initial={email} />
            <AccountField
              field="password"
              action={
                <AccountLink compact onClick={() => go({ kind: "forgot" })}>
                  Forgot password?
                </AccountLink>
              }
            />
          </Form>
          <div className="flex items-center gap-4.25 text-sm/normal text-muted before:h-px before:flex-1 before:bg-line after:h-px after:flex-1 after:bg-line forced-colors:before:bg-[ButtonText] forced-colors:after:bg-[ButtonText]">
            or
          </div>
          {settings}
          <p className="text-center text-[15px] leading-[1.56] text-muted">
            New to Stream I/O?{" "}
            <AccountLink onClick={() => go({ kind: "signup" })}>Create an account</AccountLink>
          </p>
        </Frame>
      );
    case "restore":
      return (
        <Frame
          icon="person"
          title="Resume a session"
          text="Check this browser for an active account session on this server."
        >
          <Form action="Check session" fail={fail} send={async (_, signal) => done(await restore(signal))} />
          <AccountLink onClick={() => go({ kind: "signin" })}>Sign in</AccountLink>
          {cancel}
        </Frame>
      );
    case "signup":
      return (
        <Frame
          title="Create an account"
          text="The server owner stores your name, email and sign-in details. Verify your email to use your profile across devices. Your profile is separate from Windows device pairing."
        >
          <Form
            action="Create account"
            fail={fail}
            send={async (get, signal) => {
              const address = get("email");
              await submit("sign-up/email", signal, {
                name: get("name"),
                email: address,
                password: get("create"),
              });
              setEmail(address);
              setResent(false);
              go({ kind: "email" });
            }}
          >
            <AccountField field="name" />
            <AccountField field="email" initial={email} />
            <AccountField field="create" />
          </Form>
          {back}
        </Frame>
      );
    default:
      return <SignInVerification {...props} />;
  }
}

function SignInVerification(props: SignInProps) {
  const { page, email, setEmail, resent, setResent, back, go, fail } = props;
  const { kind } = page;
  switch (page.kind) {
    case "email":
    case "resend":
      return (
        <Frame
          icon="mail"
          title={kind === "email" ? "Check your email" : "Verification link expired"}
          text={
            kind === "email" ? (
              <>
                Use the verification link for <bdi>{email}</bdi> within an hour. If your email is already
                verified, return to sign in.
              </>
            ) : (
              "This link expired or is invalid. Request a new email to verify your account."
            )
          }
        >
          <Form
            action="Resend email"
            fail={fail}
            send={async (get, signal) => {
              const address = email || get("email");
              await submit("send-verification-email", signal, { email: address });
              setEmail(address);
              setResent(true);
              go({ kind: "email" });
            }}
          >
            {!email && <AccountField field="email" />}
          </Form>
          {resent && (
            <p className="leading-[1.56] text-muted" role="status">
              If verification is needed, look for a new link in your inbox.
            </p>
          )}
          {back}
        </Frame>
      );
    case "verify": {
      const { token } = page;
      return (
        <Frame
          icon="mail"
          title="Verify your email"
          text="Confirm that you requested this Stream I/O account. Only continue if you recognize the request."
        >
          <Form
            action="Verify email"
            fail={fail}
            send={async (_, signal) => {
              await submit("verify-email", signal, { token });
              go({ kind: "verified" });
            }}
          />
          {back}
        </Frame>
      );
    }
    case "verified":
      return (
        <Frame icon="shield" title="Email verified" text="You can now sign in with your password.">
          {back}
        </Frame>
      );
    default:
      return <SignInChallenge {...props} />;
  }
}

function SignInChallenge({ page, email, back, settings, go, fail, done }: SignInProps) {
  const { kind } = page;
  switch (page.kind) {
    case "otp":
    case "backup": {
      const backup = kind === "backup";
      return (
        <Frame
          icon={backup ? "key" : "phone"}
          title={backup ? "Use a recovery code" : "Two-factor verification"}
          text={
            backup ? (
              "Enter one unused recovery code, including the hyphen. Each code works once."
            ) : (
              <>
                Enter a fresh six-digit code from your authenticator app for <bdi>{email}</bdi>. Codes change
                every 30 seconds.
              </>
            )
          }
        >
          <CodeForm
            field={backup ? "backup" : "otp"}
            action="Verify and sign in"
            fail={fail}
            send={async (code, signal) => {
              done(await verifyCode(signal, code, backup));
            }}
          />
          <AccountLink onClick={() => go({ kind: backup ? "otp" : "backup" })}>
            {backup ? "Use my authenticator" : "Use a recovery code"}
          </AccountLink>
          {backup && (
            <AccountLink onClick={() => go({ kind: "lost" })}>I don’t have either method</AccountLink>
          )}
          {back}
        </Frame>
      );
    }
    case "lost":
      return (
        <Frame
          icon="lock"
          title="Sign-in is blocked"
          text="You need your authenticator or an unused recovery code. A password reset won’t remove this step. You can return to account settings or try signing in again."
        >
          {settings}
          {back}
        </Frame>
      );
    default:
      return null;
  }
}
