import { SetupIcon } from "./SetupIcon";
import { Children, type ComponentPropsWithRef, type ReactNode, type Ref } from "react";

// The setup executable embeds only this entry point. Keep these shared
// replay and live controls independent of the separate account interface.
type Content = { children: ReactNode };
const emphasis = "text-slate-950 dark:text-slate-100";
const accent = "text-teal-700 dark:text-teal-300";
const surface = "rounded-2xl border border-slate-300 bg-white py-1 dark:border-slate-700 dark:bg-slate-900";
const panel = `${surface} divide-y divide-slate-200 px-5 dark:divide-slate-700`;

export function SetupWindow({
  title,
  footer,
  device,
  children,
}: Content & { title: string; footer: string; device?: "host" | "laptop" }) {
  return (
    <div className="has-data-centered:grid has-data-centered:min-h-screen has-data-centered:content-center has-data-[centered=compact]:[&>:is(header,footer)]:py-2">
      <header
        className={`flex flex-col gap-2 border-b border-slate-300 py-3 font-semibold sm:flex-row sm:items-center sm:justify-between dark:border-slate-700 ${emphasis}`}
      >
        <strong className="flex items-center gap-2.5 text-2xl">
          <svg aria-hidden="true" viewBox="0 0 192 192" className="size-10 shrink-0 forced-color-adjust-none">
            <rect width="192" height="192" rx="40" fill="#08111d" />
            <g fill="#56d9c6" transform="skewX(-15)">
              <rect x="64" y="58" width="24" height="76" rx="10" />
              <rect x="110" y="34" width="24" height="124" rx="10" />
              <rect x="156" y="48" width="24" height="96" rx="10" />
            </g>
          </svg>
          <span>
            Stream <span className={accent}>I/O</span>
          </span>
        </strong>
        {device ? (
          <span className="flex w-fit items-center gap-2 rounded-full border border-slate-300 bg-white px-3 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-900">
            <SetupIcon name={device === "host" ? "monitor" : "laptop"} />
            {title}
          </span>
        ) : (
          <span>{title}</span>
        )}
      </header>
      {children}
      <footer className="border-t border-slate-300 py-3 text-sm leading-6 dark:border-slate-700">
        {footer}
      </footer>
    </div>
  );
}

export function Screen({
  ref,
  children,
  compact,
  centered,
}: Content & { ref?: Ref<HTMLElement>; compact?: boolean | "desktop"; centered?: boolean }) {
  return (
    <main
      ref={ref}
      tabIndex={-1}
      data-centered={centered ? (compact === "desktop" ? "compact" : "") : undefined}
      className={
        compact === "desktop"
          ? "space-y-[calc(0.5rem+var(--desktop-spacing))] py-[calc(0.375rem+var(--desktop-spacing))] outline-none [--desktop-spacing:clamp(0px,5vh-2.25rem,0.5rem)]"
          : compact
            ? "space-y-3 py-4 outline-none"
            : "space-y-4 py-6 outline-none"
      }
      onKeyDownCapture={(event) => {
        // Holding Start must not activate Stop when focus moves to it.
        if (event.repeat && (event.key === "Enter" || event.key === " ")) event.preventDefault();
      }}
    >
      {children}
    </main>
  );
}

export function Heading({ children }: Content) {
  return (
    <h1
      className={`text-3xl leading-tight font-bold tracking-tight text-balance sm:text-4xl lg:text-5xl ${emphasis}`}
    >
      {children}
    </h1>
  );
}

export function Note({ children }: Content) {
  return <p className="text-sm leading-6 text-pretty">{children}</p>;
}

export function Steps({ children }: Content) {
  return (
    <ol className={panel} role="list">
      {Children.map(children, (step, index) => (
        <li className="flex items-start gap-3 py-3">
          <span
            aria-hidden="true"
            className={`size-7 shrink-0 rounded-full bg-teal-50 text-center leading-7 font-bold dark:bg-teal-950 ${accent}`}
          >
            {index + 1}
          </span>
          {step}
        </li>
      ))}
    </ol>
  );
}

export function Measurements({
  rows,
  compact,
}: {
  rows: readonly (readonly [string, string])[];
  compact?: boolean;
}) {
  const layout = compact ? `${surface} grid gap-x-6 px-3 text-sm sm:grid-cols-2 sm:px-4` : panel;
  const row = compact
    ? "flex flex-wrap justify-between gap-x-2 py-1.5 sm:flex-col sm:justify-start"
    : "flex flex-col gap-x-4 gap-y-1 py-2.5 sm:flex-row sm:flex-wrap sm:justify-between";
  return (
    <dl className={layout}>
      {rows.map(([stage, value]) => (
        <div key={stage} className={row}>
          <dt>{stage}</dt>
          <dd className={`font-semibold tabular-nums ${emphasis}`}>{value}</dd>
        </div>
      ))}
    </dl>
  );
}

export function Actions({ children, align = "start" }: Content & { align?: "start" | "end" }) {
  const placement = align === "end" ? "sm:justify-end" : "sm:justify-start";
  return (
    <div
      data-slot="actions"
      className={`flex flex-col gap-4 pt-1 sm:flex-row sm:flex-wrap sm:items-center ${placement}`}
    >
      {children}
    </div>
  );
}

const focus =
  "scroll-my-3 focus-visible:outline-3 focus-visible:outline-offset-4 focus-visible:outline-slate-950 dark:focus-visible:outline-white forced-colors:focus-visible:outline-current";
export const inputClasses = `my-0.5 size-5 shrink-0 cursor-pointer accent-teal-700 dark:accent-teal-300 ${focus}`;

export function Check({
  checked,
  change,
  children,
}: Content & { checked: boolean; change: (checked: boolean) => void }) {
  return (
    <label className={`flex cursor-pointer items-start gap-3 ${emphasis}`}>
      <input
        className={inputClasses}
        type="checkbox"
        checked={checked}
        onChange={(event) => change(event.target.checked)}
      />
      {children}
    </label>
  );
}

const variants = {
  primary:
    "border-transparent bg-teal-700 text-white enabled:hover:bg-teal-800 dark:bg-teal-300 dark:text-slate-950 dark:enabled:hover:bg-teal-200",
  secondary: `border-slate-500 bg-white enabled:hover:bg-slate-100 dark:bg-slate-800 dark:enabled:hover:bg-slate-700 ${emphasis}`,
};

type ButtonProps = Pick<ComponentPropsWithRef<"button">, "ref" | "disabled" | "onClick" | "children"> & {
  variant?: keyof typeof variants;
  "aria-describedby"?: string;
};

export function Button({ variant = "primary", ...props }: ButtonProps) {
  return (
    <button
      type="button"
      data-slot="button"
      data-variant={variant}
      {...props}
      className={`min-h-12 max-w-full cursor-pointer rounded-xl border px-5 py-2.5 font-semibold disabled:cursor-default disabled:bg-slate-200 disabled:text-slate-600 dark:disabled:bg-slate-800 dark:disabled:text-slate-300 ${variants[variant]} ${focus}`}
    />
  );
}
