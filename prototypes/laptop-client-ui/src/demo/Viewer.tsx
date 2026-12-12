import { useRef, type Dispatch, type Ref } from "react";
import { Icon } from "../Icon";
import { Landscape } from "../Landscape";
import { Actions } from "../ui/Actions";
import { Button } from "../ui/Button";
import { Panel } from "../ui/Panel";
import type { DemoEvent, Session } from "./session";

const errors = {
  timeout: { title: "Connection timed out", hint: "You can retry this demo host once." },
  interrupted: { title: "Preview interrupted", hint: "Retry to reopen the local illustration." },
  exhausted: { title: "Connection timed out again", hint: "No retries left. Return to the host picker." },
};

function summary(session: Session) {
  const { host } = session;
  switch (session.kind) {
    case "idle": {
      const notices = { canceled: "Demo connection canceled", switched: "Choose a demo host" };
      const ready = host.available ? "Ready to preview" : "Demo host unavailable";
      return { status: session.notice ? notices[session.notice] : ready, context: host.name };
    }
    case "pending": {
      const progress = { connect: "Connecting to", reconnect: "Reconnecting to", retry: "Retrying" };
      return {
        status: `${progress[session.mode]} demo host: ${host.name}`,
        context: session.timeout ? "Simulating a timeout" : host.name,
      };
    }
    case "preview":
      return { status: "Demo preview active", context: host.name + " · Local illustration, not video" };
    case "error":
      return {
        status: `${errors[session.reason].title} · ${host.name}${session.reason === "exhausted" ? " · No retries left" : ""}`,
        context: "Simulated demo failure",
      };
  }
}

const caption = "text-xs/[normal] font-bold tracking-[.14em] @max-[501px]:text-[10px]";
const shade =
  "absolute inset-0 bg-linear-[90deg,var(--forest),color-mix(in_srgb,var(--forest)_90%,transparent)_28%,color-mix(in_srgb,var(--forest)_64%,transparent)_50%,transparent_74%] " +
  "@max-[501px]:bg-linear-to-r @max-[501px]:from-forest @max-[501px]:via-forest/76 @max-[501px]:via-53% @max-[501px]:to-transparent @max-[501px]:to-78%";

function Scene({ session }: { session: Session }) {
  if (session.kind === "preview") {
    return (
      <>
        <Landscape active />
        <span
          className={`${caption} absolute top-5 left-5 rounded-md bg-forest px-3 py-2 forced-colors:bg-[Canvas]`}
        >
          SYNTHETIC SCENE
        </span>
        <h2 className="sr-only" id="preview-heading">
          Synthetic scene preview
        </h2>
      </>
    );
  }
  const error = session.kind === "error" ? errors[session.reason] : undefined;
  const pending = session.kind === "pending";
  const standby = session.host.available
    ? "Connect to view the sample scene."
    : "Select an available demo host.";
  return (
    <>
      <Landscape active={false} />
      <div className={shade} aria-hidden="true" />
      <div className="relative max-w-[59%] px-[6%] py-7 @max-[701px]:max-w-[63%] @max-[501px]:max-w-[65%]">
        <span className={`${caption} flex items-center gap-2 text-light`}>
          <Icon className="size-4" name={error ? "warning" : pending ? "clock" : "pause"} />
          {error ? "DEMO ERROR" : pending ? "DEMO CONNECTION" : "STANDBY"}
        </span>
        <h2
          id="preview-heading"
          className="mt-3.5 mb-2 text-[clamp(24px,4cqw,36px)] leading-[1.2] font-bold tracking-[-.04em] @max-[501px]:mt-2.5 @max-[501px]:mb-1.25 @max-[501px]:text-[22px]"
        >
          {error?.title ?? (pending ? "Opening preview" : "No preview open")}
        </h2>
        <p className="text-[clamp(14px,2cqw,16px)] leading-normal text-[#edf4fa] @max-[501px]:text-[13px] @max-[501px]:text-balance">
          {error?.hint ?? (pending ? "Waiting for the local demo." : standby)}
        </p>
      </div>
    </>
  );
}

type ViewerProps = {
  session: Session;
  send: Dispatch<DemoEvent>;
  action: Ref<HTMLButtonElement>;
};

function MainAction({ session, send, action }: ViewerProps) {
  if (session.kind === "pending" || session.kind === "preview") {
    return (
      <Button
        ref={action}
        variant="secondary"
        leading={<Icon name="close" />}
        onClick={() => send({ type: "stop" })}
      >
        {session.kind === "pending" ? "Cancel" : "Disconnect"}
      </Button>
    );
  }
  if (session.kind === "error" && session.reason === "exhausted") {
    return (
      <Button ref={action} onClick={() => send({ type: "switch" })}>
        Back to host picker
      </Button>
    );
  }
  return (
    <Button
      ref={action}
      leading={<Icon name={session.kind === "error" ? "retry" : "play"} />}
      onClick={() => send({ type: "start" })}
      disabled={!session.host.available}
    >
      {session.kind === "error" ? `Retry ${session.host.name}` : "Connect to demo"}
    </Button>
  );
}

const viewerButtons = "w-full @max-[701px]:*:px-3 @max-[501px]:*:min-h-11 @max-[501px]:*:w-full";

function ConnectionControls({ session, send, action }: ViewerProps) {
  const trigger = useRef<HTMLButtonElement>(null);
  const { status, context } = summary(session);
  return (
    <footer
      onClickCapture={(event) => {
        // Ignore repeated clicks on a control whose purpose just changed.
        if (event.detail > 1) event.stopPropagation();
      }}
      onKeyDown={(event) => {
        if (event.key === "Escape" && session.kind === "preview" && session.actionsOpen) {
          event.preventDefault();
          send({ type: "toggleActions" });
          trigger.current?.focus();
        }
      }}
    >
      <div className="flex flex-col items-start gap-3.5 p-4">
        <div className="w-full @min-[501px]:flex @min-[501px]:flex-wrap @min-[501px]:items-baseline @min-[501px]:justify-between @min-[501px]:gap-x-3 @min-[501px]:gap-y-1">
          <span className="font-[650] tracking-[-.02em] @max-[501px]:text-[15px]" role="status">
            {status}
          </span>
          <p className="text-[13px] leading-[1.4] text-muted @max-[501px]:mt-0.5">{context}</p>
        </div>
        <Actions className={`${viewerButtons} @min-[501px]:*:flex-1`}>
          {/* A press on Cancel must not complete on Retry or Disconnect. */}
          <MainAction key={session.kind} session={session} send={send} action={action} />
          {session.kind === "idle" && session.host.available && (
            <Button
              variant="secondary"
              leading={<Icon name="clock" />}
              onClick={() => send({ type: "start", simulateTimeout: true })}
            >
              Simulate timeout
            </Button>
          )}
          {session.kind === "error" && session.reason !== "exhausted" && (
            <Button variant="secondary" onClick={() => send({ type: "switch" })}>
              Back to host picker
            </Button>
          )}
          {session.kind === "preview" && (
            <Button
              ref={trigger}
              variant="secondary"
              aria-expanded={session.actionsOpen}
              aria-controls="connection-actions"
              onClick={() => send({ type: "toggleActions" })}
              trailing={<Icon name="down" />}
            >
              Connection actions
            </Button>
          )}
        </Actions>
      </div>
      {session.kind === "preview" && (
        <Actions
          id="connection-actions"
          className={`${viewerButtons} px-4 pb-4 @min-[501px]:grid @min-[501px]:grid-cols-(--panel-pair)`}
          hidden={!session.actionsOpen}
        >
          <Button className="col-span-full" variant="secondary" onClick={() => send({ type: "start" })}>
            Reconnect to {session.host.name}
          </Button>
          <Button variant="secondary" onClick={() => send({ type: "switch" })}>
            Switch host
          </Button>
          <Button variant="secondary" onClick={() => send({ type: "interrupt" })}>
            Simulate interruption
          </Button>
        </Actions>
      )}
    </footer>
  );
}

export function Viewer({ session, send, action }: ViewerProps) {
  const height =
    session.kind === "preview" && session.actionsOpen
      ? "@min-[501px]:min-h-[38cqw]"
      : "@min-[501px]:min-h-[clamp(245px,50cqw,max(245px,100dvh-386px))]";
  return (
    <Panel
      className="viewer @container flex flex-col overflow-hidden max-[781px]:rounded-[14px]"
      aria-labelledby="preview-heading"
      footer={<ConnectionControls session={session} send={send} action={action} />}
    >
      <div
        className={`relative isolate grid flex-1 items-center overflow-hidden bg-forest text-white @max-[501px]:min-h-[max(186px,52cqw)] ${height}`}
        data-testid="preview"
      >
        <Scene key={session.kind} session={session} />
      </div>
    </Panel>
  );
}
