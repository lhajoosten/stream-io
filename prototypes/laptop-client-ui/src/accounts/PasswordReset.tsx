import type { ReactNode } from "react";
import { AccountField, Form } from "./Controls";
import { AccountError, submit } from "./api";
import { Button } from "../ui/Button";
import { Frame } from "./Frame";
import type { FlowActions } from "./Flow";

export type ResetStep =
  | { kind: "forgot" | "resetmail" | "expired" | "updated" }
  | { kind: "reset"; token: string };

type ResetProps = Omit<FlowActions, "done"> & {
  page: ResetStep;
  email: string;
  setEmail: (value: string) => void;
  back: ReactNode;
  cancel: ReactNode;
  signedIn: boolean;
  close: () => void;
};

export function PasswordReset({
  page,
  email,
  setEmail,
  back,
  cancel,
  signedIn,
  close,
  go,
  fail,
  changed,
}: ResetProps) {
  switch (page.kind) {
    case "forgot":
      return (
        <Frame
          icon="mail"
          title="Forgot password?"
          text="Request a reset link by email. You’ll still need your second factor if it’s enabled."
        >
          <Form
            action="Send reset link"
            fail={fail}
            send={async (get, signal) => {
              const address = get("email");
              await submit("request-password-reset", signal, { email: address });
              setEmail(address);
              go({ kind: "resetmail" });
            }}
          >
            <AccountField field="email" initial={email} />
          </Form>
          {signedIn ? cancel : back}
        </Frame>
      );
    case "resetmail":
      return (
        <Frame
          icon="mail"
          title="Check your email"
          text={
            <>
              If an account exists for <bdi>{email}</bdi>, look for a password reset link. It expires in 15
              minutes.
            </>
          }
        >
          <Button variant="link" onClick={() => go({ kind: "forgot" })}>
            Request another link
          </Button>
          {signedIn ? (
            <Button variant="link" onClick={close}>
              Return to Security
            </Button>
          ) : (
            back
          )}
        </Frame>
      );
    case "expired":
      return (
        <Frame
          icon="lock"
          title="Reset link expired"
          text="This password reset link is invalid, expired or already used."
        >
          <Button onClick={() => go({ kind: "forgot" })}>Request another link</Button>
          {back}
        </Frame>
      );
    case "reset": {
      const { token } = page;
      return (
        <Frame
          icon="lock"
          title="Choose a new password"
          text="Resetting signs you out on all devices. Two-factor authentication stays as it is."
        >
          <Form
            action="Reset password"
            fail={fail}
            send={async (get, signal) => {
              const newPassword = get("next");
              if (newPassword !== get("confirm")) throw new AccountError("PASSWORD_MISMATCH");
              await submit("reset-password", signal, { token, newPassword });
              changed(null);
              go({ kind: "updated" });
            }}
          >
            <AccountField field="next" />
            <AccountField field="confirm" />
          </Form>
          {back}
        </Frame>
      );
    }
    case "updated":
      return (
        <Frame
          icon="shield"
          title="Password updated"
          text="Sign in again with your new password and any required second factor."
        >
          {back}
        </Frame>
      );
  }
}
