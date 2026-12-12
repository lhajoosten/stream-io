import type { ComponentProps, Ref } from "react";
import { Icon } from "../Icon";
import { duration } from "../insights/Metrics";
import { Actions } from "../ui/Actions";
import { Button, type ButtonProps } from "../ui/Button";
import type { Reason } from ".";
import { PlayerAction } from "./Shared";
import type { useMotion } from "./usePlayback";

export const overlayButton = [
  "pointer-events-auto relative flex min-h-(--control) min-w-(--control) shrink-0 items-center justify-center rounded-full text-sm text-white!",
  "enabled:hover:bg-white/22 focus-visible:bg-white/22 aria-expanded:bg-white/22 disabled:opacity-55",
  "focus-visible:outline-2! focus-visible:outline-white! focus-visible:-outline-offset-2!",
  "forced-colors:outline forced-colors:outline-[ButtonText] forced-colors:-outline-offset-3",
  "forced-colors:focus-visible:outline-3! forced-colors:focus-visible:outline-[Highlight]! forced-colors:focus-visible:-outline-offset-3!",
].join(" ");

export const overlaySurface =
  "forced-colors:border forced-colors:border-[CanvasText] forced-colors:bg-[Canvas] forced-colors:text-[CanvasText]";
export const tip = `pointer-events-none absolute z-4 rounded-md bg-[#101923] px-2.25 py-1.25 text-[13px] text-white ${overlaySurface}`;
const message = `rounded-lg bg-[#050d18]/90 px-3 py-2 text-[13px] leading-[1.4] text-white text-shadow-none ${overlaySurface}`;

const tipPlacement = {
  above: "bottom-[calc(100%+6px)]",
  below: "top-[calc(100%+var(--details)+6px)]",
  start: "bottom-[calc(100%+6px)] left-0",
  end: "top-[calc(100%+var(--details)+6px)] right-0 group-hover:block",
};

type ControlProps = Omit<ButtonProps, "variant" | "leading" | "children" | "className"> & {
  label: string;
  icon: ComponentProps<typeof Icon>["name"];
  caption?: boolean;
  variant?: keyof typeof tipPlacement | "disconnect" | "preview";
  marked?: boolean;
};

export function Control({ label, icon, caption, variant = "above", marked, ...props }: ControlProps) {
  const appearance =
    variant === "preview"
      ? "flex min-h-11 min-w-11 shrink-0 items-center justify-center rounded-full bg-surface! text-foreground!"
      : variant === "disconnect"
        ? `${overlayButton} peer bg-white/14! inset-ring inset-ring-white/30 enabled:hover:bg-[#aa2b3d]! @[631px]:ml-2 @[1001px]:px-4`
        : `${overlayButton} data-active:bg-[#12645c]! ${caption ? "@[1001px]:px-3" : ""}`;
  const iconProps = {
    name: icon,
    className:
      variant === "preview"
        ? "size-4.5"
        : marked
          ? "size-5.5 fill-[#68e6d3] text-[#68e6d3] forced-colors:fill-[ButtonText] forced-colors:text-[ButtonText]"
          : "size-5.5",
  };
  return (
    <Button
      {...props}
      variant="quiet"
      className={`group gap-2 font-semibold ${appearance}`}
      aria-label={label}
      title={label}
      data-marked={marked || undefined}
      leading={<Icon {...iconProps} />}
    >
      {caption && <span className="@max-[1001px]:hidden">{label}</span>}
      {variant !== "preview" && variant !== "disconnect" && (
        <span
          aria-hidden="true"
          className={`${tip} ${tipPlacement[variant]} hidden whitespace-nowrap group-focus-visible:block ${caption ? "@[1001px]:hidden!" : ""}`}
        >
          {label}
        </span>
      )}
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
        marked={elapsedMs !== undefined}
        aria-describedby="sp-mark-help"
        onMouseDown={(event) => event.preventDefault()}
        onClick={onMark}
      />
      <span className="sr-only" id="sp-mark-help">
        Replace the last mark with recent counts. No screen or sound is recorded.
      </span>
      <span
        role="status"
        className="sp-mark-status absolute bottom-[calc(100%+8px)] left-0 z-3 @max-[631px]:bottom-[calc(100%+44px)]"
      >
        {elapsedMs !== undefined && (
          <span
            key={elapsedMs}
            className={`${message} flex items-center gap-2 tabular-nums opacity-0 transition-opacity delay-2700 duration-300 motion-reduce:delay-3000 motion-reduce:duration-0 starting:opacity-100`}
          >
            <span className="text-[#68e6d3] forced-colors:text-[CanvasText]">
              <Icon name="flag" />
            </span>
            Marked at {duration(elapsedMs)}. View in Diagnostics.
          </span>
        )}
      </span>
    </>
  );
}

export function MotionControl({
  paused,
  rate,
  toggleMotion,
  preview = false,
}: ReturnType<typeof useMotion> & { preview?: boolean }) {
  const layout = preview
    ? "col-span-full min-w-40 gap-2.5 text-muted max-[561px]:min-w-0"
    : "gap-1.5 text-[#e4edf5] @[1200px]:w-[154px]";
  return (
    <div className={`sp-cadence flex items-center text-[13px] tabular-nums ${layout}`}>
      <Control
        label={paused ? "Resume motion" : "Pause motion"}
        icon={paused ? "play" : "pause"}
        variant={preview ? "preview" : "start"}
        onClick={toggleMotion}
      />
      <span className={preview ? undefined : "leading-[1.3] @max-[1200px]:hidden"}>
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
    <Actions id="sp-simulations" className="border-t border-line pt-2" hidden={!open}>
      {(test ? testCases : playCases).map(([label, reason]) => (
        <PlayerAction
          key={label}
          variant="secondary"
          className={
            test ? "bg-surface!" : "w-full justify-start! bg-surface! focus-visible:outline-offset-0!"
          }
          onClick={() => stop(reason)}
        >
          {label}
        </PlayerAction>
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
        variant="below"
        disabled={!available}
        data-active={practicing || undefined}
        aria-describedby="sp-instructions"
        onMouseDown={(event) => {
          if (practicing) event.preventDefault();
        }}
        onClick={onToggle}
      />
      <span
        id="sp-instructions"
        className={
          practicing ? `${message} absolute top-[calc(100%+var(--details)+8px)] right-0 grid` : "sr-only"
        }
      >
        <strong>Local practice {practicing ? "on" : "off"}</strong>
        <span>Click or use arrows · Esc to stop</span>
      </span>
    </>
  );
}
