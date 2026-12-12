import type { ComponentProps, Ref } from "react";
import { Icon } from "../Icon";
import { duration } from "../insights/Metrics";
import { Actions } from "../ui/Actions";
import { Button, type ButtonProps } from "../ui/Button";
import type { Reason } from ".";
import type { useMotion } from "./usePlayback";

type ControlProps = Omit<ButtonProps, "variant" | "leading" | "children"> & {
  label: string;
  icon: ComponentProps<typeof Icon>["name"];
  caption?: boolean;
};

export function Control({ label, icon, caption, className = "", ...props }: ControlProps) {
  return (
    <Button
      {...props}
      variant="quiet"
      className={`sp-control relative flex shrink-0 items-center justify-center gap-2 rounded-full font-semibold ${className}`}
      aria-label={label}
      title={label}
      leading={<Icon name={icon} />}
    >
      {caption && <span className="sp-caption">{label}</span>}
    </Button>
  );
}

export function MarkControl({ elapsedMs, onMark }: { elapsedMs?: number; onMark: () => void }) {
  return (
    <>
      <Control
        icon="flag"
        label="Mark a stutter"
        caption
        className="sp-mark"
        data-marked={elapsedMs !== undefined || undefined}
        aria-describedby="sp-mark-help"
        onMouseDown={(event) => event.preventDefault()}
        onClick={onMark}
      />
      <span className="sr-only" id="sp-mark-help">
        Replace the last mark with recent counts. No screen or sound is recorded.
      </span>
      <span role="status" className="sp-mark-status">
        {elapsedMs !== undefined && (
          <span key={elapsedMs} className="flex items-center gap-2 rounded-lg px-3 py-2 tabular-nums">
            <Icon name="flag" />
            Marked at {duration(elapsedMs)}. View in Diagnostics.
          </span>
        )}
      </span>
    </>
  );
}

export function MotionControl({ paused, rate, toggleMotion }: ReturnType<typeof useMotion>) {
  return (
    <div className="sp-cadence flex items-center gap-2.5 tabular-nums">
      <Control
        label={paused ? "Resume motion" : "Pause motion"}
        icon={paused ? "play" : "pause"}
        onClick={toggleMotion}
      />
      <span>
        Local motion
        <br />
        {paused ? "Paused" : rate == null ? "Measuring…" : rate + " updates/s"}
      </span>
    </div>
  );
}

const testCases = [
  ["Missing host", "Host unavailable"],
  ["Software fallback", "Software fallback"],
  ["Stalled presentation", "Presentation stalled"],
] as const;
const playCases = [
  ["Timeout", "Connection timed out"],
  ["Lost connection", "Connection lost"],
  ["Display loss", "Display unavailable"],
  ["Revoke access", "Access revoked"],
  ["Unconfirmed cleanup", "Cleanup unconfirmed"],
] as const;

export function SimulationCases({
  test,
  open,
  stop,
}: {
  test: boolean;
  open: boolean;
  stop: (reason: Reason) => void;
}) {
  return (
    <Actions id="sp-simulations" className="sp-cases" hidden={!open}>
      {(test ? testCases : playCases).map(([label, reason]) => (
        <Button key={label} variant="secondary" onClick={() => stop(reason)}>
          {label}
        </Button>
      ))}
    </Actions>
  );
}

export function PracticeControl({
  ref,
  available,
  practicing,
  onToggle,
}: {
  ref: Ref<HTMLButtonElement>;
  available: boolean;
  practicing: boolean;
  onToggle: () => void;
}) {
  return (
    <>
      <Control
        ref={ref}
        icon="gamepad"
        label={practicing ? "Stop practice" : "Start practice"}
        caption
        className="sp-practice-toggle"
        disabled={!available}
        data-active={practicing || undefined}
        aria-describedby="sp-instructions"
        onMouseDown={(event) => {
          if (practicing) event.preventDefault();
        }}
        onClick={onToggle}
      />
      <span id="sp-instructions" className={practicing ? "sp-practice-hint" : "sr-only"}>
        <strong>Local practice {practicing ? "on" : "off"}</strong>
        <span>Click or use arrows · Esc to stop</span>
      </span>
    </>
  );
}
