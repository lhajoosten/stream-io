import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { FormProgress, SymbolIcon, stepGrid, type SymbolName } from "./Controls";

export function Frame({
  title,
  text,
  icon,
  children,
}: {
  title: string;
  text: ReactNode;
  icon?: SymbolName;
  children: ReactNode;
}) {
  const heading = useRef<HTMLHeadingElement>(null);
  const [busy, setBusy] = useState(false);
  useLayoutEffect(() => {
    heading.current?.focus({ preventScroll: true });
    window.scrollTo(0, 0);
  }, []);
  return (
    <section className={stepGrid} aria-labelledby="account-title">
      <div data-slot="step-heading" className="mb-2.5">
        {icon && (
          <span className="mb-5 grid size-13.5 place-items-center rounded-2xl border border-[color-mix(in_srgb,var(--accent)_25%,var(--panel))] bg-selected text-accent [@media(max-height:800px)]:mb-3">
            <SymbolIcon name={icon} className="size-6.25" />
          </span>
        )}
        <h1
          className="text-[clamp(30px,2.85cqw,43px)] leading-[1.16] font-[680] tracking-[-.045em] text-balance outline-none"
          id="account-title"
          ref={heading}
          tabIndex={-1}
        >
          {title}
        </h1>
        <p className="mt-3 leading-[1.56] text-muted">{text}</p>
      </div>
      <FormProgress.Provider value={setBusy}>
        {/* Do not offer cancellation of a mutation that has already reached the server. */}
        <fieldset className={stepGrid} disabled={busy}>
          {children}
        </fieldset>
      </FormProgress.Provider>
    </section>
  );
}
