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

function Scene({ session }: { session: Session }) {
  if (session.kind === "preview") {
    return (
      <>
        <Landscape active />
        <span className="scene-label">SYNTHETIC SCENE</span>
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
      <div className="empty-view">
        <span className="phase flex items-center gap-2">
          <Icon name={error ? "warning" : pending ? "clock" : "pause"} />
          {error ? "DEMO ERROR" : pending ? "DEMO CONNECTION" : "STANDBY"}
        </span>
        <h2 id="preview-heading">{error?.title ?? (pending ? "Opening preview" : "No preview open")}</h2>
        <p>{error?.hint ?? (pending ? "Waiting for the local demo." : standby)}</p>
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
        <div className="summary">
          <span className="status" role="status">
            {status}
          </span>
          <p>{context}</p>
        </div>
        <Actions className="control-actions w-full">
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
          className="connection-actions px-4 pb-4"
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
  return (
    <Panel
      className="viewer @container flex flex-col overflow-hidden"
      aria-labelledby="preview-heading"
      footer={<ConnectionControls session={session} send={send} action={action} />}
    >
      <div className={session.kind === "preview" ? "viewport active" : "viewport"} data-testid="preview">
        <Scene key={session.kind} session={session} />
      </div>
    </Panel>
  );
}
