import type { ComponentProps, ReactNode } from "react";
import { PanelPair } from "../ui/Panel";

export const pageTitle =
  "rounded-sm text-[clamp(30px,3.2vw,42px)] leading-[1.16] font-[680] tracking-[-.045em] focus-visible:outline-3 focus-visible:outline-offset-3 focus-visible:outline-focus";
const panelLayout =
  "grid content-center gap-4 *:min-w-0 max-[521px]:gap-3 max-[521px]:rounded-xl max-[521px]:p-4.5";
export const panel = `${panelLayout} p-[clamp(20px,2.5vw,32px)]`;
export const hero = `${panelLayout} grid-cols-(--panel-pair) items-center bg-radial-[at_86%_50%] from-selected to-transparent to-55% p-[clamp(24px,4vw,56px)] max-[781px]:grid-cols-1 max-[781px]:gap-3.5`;
export const heroTitle =
  "my-3.5 text-[clamp(24px,2.4vw,32px)] leading-tight font-bold tracking-tight max-[781px]:my-2";
export const heading = "text-xl leading-tight font-bold tracking-tight";
export const kicker = "text-sm font-bold text-accent";
export const description = "text-[15px] leading-normal text-muted max-[521px]:text-sm/normal";
export const actions =
  "max-[521px]:gap-2 max-[521px]:*:w-full max-[521px]:*:justify-center min-[521px]:gap-3";
export const link =
  "flex min-h-11 items-center gap-2.5 rounded-lg p-2 text-sm font-semibold hover:bg-surface hover:text-foreground max-[521px]:gap-1.5 max-[521px]:text-[13px]";
export const controlFocus =
  "scroll-my-3 focus-visible:outline-3 focus-visible:outline-offset-3 focus-visible:outline-focus";
export const select = `${controlFocus} min-h-11 min-w-0 max-w-full rounded-lg border border-muted bg-surface px-2.5 py-2 text-foreground`;

export function RehearsalPair({ children }: { children: ReactNode }) {
  return (
    <PanelPair className="ep-layout gap-5.5 max-[781px]:grid-cols-1 max-[781px]:gap-3.5">
      {children}
    </PanelPair>
  );
}

export const sidePanel = `${panel} bg-radial-[at_50%_10%] from-selected to-transparent to-55%`;

export function Aside({ children }: { children: ReactNode }) {
  return (
    <aside
      className={`${sidePanel} min-w-0 rounded-[18px] border border-line bg-panel shadow-panel forced-colors:border-[CanvasText]`}
    >
      {children}
    </aside>
  );
}

export function SimulationControls({ children }: { children: ReactNode }) {
  return (
    <details className="col-span-full border-t border-dashed border-line pt-2">
      <summary
        className={`${controlFocus} min-h-11 cursor-pointer rounded-lg p-2 text-sm/7 font-semibold text-muted hover:bg-surface hover:text-foreground`}
      >
        Simulation controls
      </summary>
      <div className="mt-2 flex flex-wrap gap-2 max-[521px]:*:w-full">{children}</div>
    </details>
  );
}

export function Checkbox({ children, ...props }: ComponentProps<"input">) {
  return (
    <label className="flex min-h-11 cursor-pointer items-center gap-2.5 text-sm">
      <input {...props} type="checkbox" className={`${controlFocus} size-4.5 flex-none accent-accent`} />
      {children}
    </label>
  );
}
