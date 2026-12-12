import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { FormProgress, SymbolIcon, type SymbolName } from "./Controls";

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
    <section className="account-body grid grid-cols-1 gap-[18px]" aria-labelledby="account-title">
      <div data-slot="step-heading" className="mb-2.5">
        {icon && (
          <span className="account-symbol mb-5 grid size-[54px] place-items-center rounded-2xl bg-selected text-accent">
            <SymbolIcon name={icon} />
          </span>
        )}
        <h1 id="account-title" ref={heading} tabIndex={-1}>
          {title}
        </h1>
        <p className="mt-3">{text}</p>
      </div>
      <FormProgress.Provider value={setBusy}>
        {/* Do not offer cancellation of a mutation that has already reached the server. */}
        <fieldset
          className="account-actions m-0 grid min-w-0 grid-cols-1 gap-[18px] border-0 p-0"
          disabled={busy}
        >
          {children}
        </fieldset>
      </FormProgress.Provider>
    </section>
  );
}
