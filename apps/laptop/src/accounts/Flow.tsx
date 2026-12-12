import { useLayoutEffect, useState } from "react";
import { Icon } from "../Icon";
import { Landscape } from "../Landscape";
import { ThemePicker } from "../ThemePicker";
import { Button } from "../ui/Button";
import { Brand, Screen } from "../ui/Screen";
import { AccountLink, SymbolIcon } from "./Controls";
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
  const back = <AccountLink onClick={() => go({ kind: "signin" })}>Back to sign in</AccountLink>;
  const cancel = <AccountLink onClick={close}>Cancel</AccountLink>;
  const local = (
    <Button size="account" variant="secondary" leading={<Icon name="laptop" />} onClick={close}>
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
      className="account-page grid min-h-dvh grid-cols-1 leading-normal [--pad:clamp(14px,1.4cqw,26px)]
        @min-[781px]/entry:grid-cols-(--panel-pair) @min-[781px]/entry:gap-(--pad) @min-[781px]/entry:p-(--pad)"
    >
      <aside
        className="account-art relative flex flex-col overflow-hidden border-line
        @max-[781px]/entry:pointer-events-none @max-[781px]/entry:col-start-1 @max-[781px]/entry:row-start-1
        @max-[781px]/entry:h-17.75 @max-[781px]/entry:justify-center @max-[781px]/entry:self-start
        @max-[781px]/entry:border-b @max-[781px]/entry:px-[clamp(16px,6cqw,26px)]
        @min-[781px]/entry:isolate @min-[781px]/entry:justify-between @min-[781px]/entry:gap-32.5
        @min-[781px]/entry:rounded-[22px] @min-[781px]/entry:border @min-[781px]/entry:bg-forest
        @min-[781px]/entry:p-[clamp(28px,4cqw,80px)] @min-[781px]/entry:text-white"
      >
        <Landscape active portrait className="absolute inset-0 -z-2 @max-[781px]/entry:hidden" />
        <div
          aria-hidden="true"
          className="absolute inset-0 -z-1 bg-[linear-gradient(#031221ad,transparent_27%,transparent_53%,#031221df_75%,#031221f2)] @max-[781px]/entry:hidden forced-colors:bg-none forced-colors:bg-[Canvas]"
        />
        <Brand variant="hero" />
        <div className="@max-[781px]/entry:hidden">
          <strong className="block text-[clamp(32px,min(4.2cqw,7.5dvh),78px)] leading-[1.08] tracking-[-.055em]">
            Leave the desk.
            <br />
            <span className="text-[color-mix(in_srgb,var(--glow)_72%,white)]">Keep the game.</span>
          </strong>
          <p className="mt-5 text-[clamp(15px,1.1cqw,21px)] text-[#e1ecf5]">
            Local game streaming for Windows
          </p>
        </div>
      </aside>
      <div
        className="grid min-w-0 grid-cols-1 grid-rows-[1fr_auto_1fr] px-[clamp(16px,1.4cqw,26px)]
        @max-[781px]/entry:col-start-1 @max-[781px]/entry:row-start-1
        @max-[781px]/entry:grid-rows-[auto_auto_1fr] @max-[781px]/entry:px-[clamp(16px,6cqw,26px)]"
      >
        <header className="flex items-start justify-end pt-2.5 pb-6 @max-[781px]/entry:pt-4 @max-[781px]/entry:pb-10">
          <ThemePicker disabled={false} />
        </header>
        <div key={kind} className="mx-auto w-full max-w-[440px]">
          {content()}
        </div>
        <footer
          className="flex items-center justify-center gap-1.75 self-end text-[13px] text-muted
          [@media(max-height:800px)]:py-5 [@media(height>800px)]:@max-[781px]/entry:py-9
          [@media(height>800px)]:@min-[781px]/entry:pt-6.5 [@media(height>800px)]:@min-[781px]/entry:pb-3"
        >
          <SymbolIcon name="shield" /> Signing in never grants access to your PC.
        </footer>
      </div>
    </Screen>
  );
}
