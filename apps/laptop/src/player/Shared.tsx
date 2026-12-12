import type { Reason } from ".";
import { Button, type ButtonProps } from "../ui/Button";

// The scene and its practice target must fit the exact same 16:9 rectangle.
export const pictureBounds = "absolute aspect-video h-auto w-[min(100%,177.77778cqh)]";
export const playerFrame = "mt-4 min-w-0 text-sm leading-[1.45] text-foreground max-[561px]:mt-2.5";
export const playerColumns = "grid grid-cols-(--panel-pair) max-[901px]:grid-cols-1";
export const sessionPanel = "pref-session text-sm leading-normal text-foreground accent-accent";

const actionSize = { size: "custom" } as const;

export function PlayerAction({ className = "", ...props }: ButtonProps) {
  return <Button {...props} {...actionSize} className={`min-h-11 px-3.5 py-2.25 text-sm ${className}`} />;
}

export function TestStages({ reason }: { reason?: Reason }) {
  const failed =
    reason === "Host unavailable"
      ? 0
      : reason === "Software fallback"
        ? 1
        : reason === "Presentation stalled"
          ? 3
          : -1;
  return (
    <section
      className={`grid content-center p-[clamp(12px,1.6vw,22px)] ${reason ? "rounded-xl bg-surface" : ""}`}
      aria-label="LAN test stages"
    >
      <h2 className="text-[1.1rem] font-bold tracking-[-.02em]">LAN test</h2>
      <dl className="mt-2 mb-3">
        {["Connection", "Encoding", "Decoding", "Presentation"].map((stage, i) => (
          <div key={stage} className="flex flex-wrap justify-between gap-1 border-b border-line py-2">
            <dt>{stage}</dt>
            <dd className="m-0 text-muted">
              {i === failed ? (
                <strong className="text-foreground">Failed (simulated)</strong>
              ) : failed >= 0 && i > failed ? (
                "Not run"
              ) : (
                "Unverified"
              )}
            </dd>
          </div>
        ))}
      </dl>
      <p className="text-[.8125rem] text-muted">
        Stream resolution and distinct frame rate unavailable. No profile recommendation.
      </p>
    </section>
  );
}

export function guardRepeat(event: React.KeyboardEvent) {
  if (event.repeat && (event.key === "Enter" || event.key === " ")) event.preventDefault();
}

export function guardDoubleClick(event: React.MouseEvent) {
  if (event.detail > 1) {
    event.preventDefault();
    event.stopPropagation();
  }
}
