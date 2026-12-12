import { useLayoutEffect, useState } from "react";
import { Icon } from "../Icon";
import { Landscape } from "../Landscape";
import { ThemePicker } from "../ThemePicker";
import { Button } from "../ui/Button";
import { Brand, Screen } from "../ui/Screen";
import { SymbolIcon } from "./Controls";
import { Frame } from "./Frame";
import { SignIn, type SignInStep } from "./SignIn";
import { PasswordReset, type ResetStep } from "./PasswordReset";
import { ManageAccount, type ManageStep } from "./ManageAccount";
import type { Session } from "./api";

export type Entry = {
  kind: "landing" | "signin" | "forgot" | "restore" | "name" | "signout" | "enable" | "replace" | "disable";
};
type Step = SignInStep | ResetStep | ManageStep;

type Props = {
  start: Entry;
  session: Session | null;
  done: (session: Session | null, message?: string) => void;
  changed: (session: Session | null) => void;
};

export type FlowActions = Pick<Props, "done" | "changed"> & {
  go: (next: Step) => void;
  fail: (code: string) => boolean;
};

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
  const back = (
    <Button variant="link" onClick={() => go({ kind: "signin" })}>
      Back to sign in
    </Button>
  );
  const cancel = (
    <Button variant="link" onClick={close}>
      Cancel
    </Button>
  );
  const local = (
    <Button variant="secondary" leading={<Icon name="laptop" />} onClick={close}>
      Continue locally
    </Button>
  );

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
    const actions = { go, fail, done, changed };
    switch (page.kind) {
      case "signin":
      case "restore":
      case "signup":
      case "email":
      case "resend":
      case "verify":
      case "verified":
      case "otp":
      case "backup":
      case "lost":
        return (
          <SignIn
            page={page}
            {...actions}
            email={email}
            setEmail={setEmail}
            resent={resent}
            setResent={setResent}
            back={back}
            cancel={cancel}
            local={local}
          />
        );
      case "forgot":
      case "resetmail":
      case "reset":
      case "expired":
      case "updated":
        return (
          <PasswordReset
            page={page}
            go={go}
            fail={fail}
            changed={changed}
            email={email}
            setEmail={setEmail}
            back={back}
            cancel={cancel}
            signedIn={!!session}
            close={close}
          />
        );
      default:
        if (!session)
          return (
            <Frame title="Session expired" text="Sign in again to make changes.">
              {back}
            </Frame>
          );
        return <ManageAccount page={page} {...actions} session={session} cancel={cancel} close={close} />;
    }
  }

  return (
    <Screen
      variant="full"
      className="account-page grid min-h-dvh grid-cols-(--panel-pair) gap-(--pad) p-(--pad)"
    >
      <aside className="account-art relative isolate flex flex-col justify-between gap-[130px] overflow-hidden rounded-[22px] border border-solid border-line">
        <Landscape active portrait />
        <Brand />
        <div>
          <strong>
            Leave the desk.
            <br />
            <span>Keep the game.</span>
          </strong>
          <p>Local game streaming for Windows</p>
        </div>
      </aside>
      <div className="account-stack grid min-w-0 grid-cols-1 grid-rows-[1fr_auto_1fr]">
        <header className="flex items-start justify-end pt-2.5 pb-6">
          <ThemePicker disabled={false} />
        </header>
        <div key={kind} className="mx-auto w-full max-w-[440px]">
          {content()}
        </div>
        <footer className="flex items-center justify-center gap-[7px] self-end pt-[26px] pb-3 text-[13px]">
          <SymbolIcon name="shield" /> Signing in never grants access to your PC.
        </footer>
      </div>
    </Screen>
  );
}
