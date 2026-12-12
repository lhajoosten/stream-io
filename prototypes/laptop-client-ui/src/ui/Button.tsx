import type { ComponentPropsWithRef, ReactNode } from "react";

const action =
  "action flex min-h-[46px] max-w-full items-center justify-center gap-[9px] rounded-[10px] border border-solid px-4 py-2.5 text-[14px] disabled:cursor-not-allowed disabled:bg-surface disabled:text-muted";

const variants = {
  primary: `${action} border-transparent bg-accent font-[650] text-on-accent enabled:hover:bg-hover`,
  secondary: `${action} border-line bg-panel font-[560] text-foreground enabled:hover:border-muted enabled:hover:bg-surface`,
  link: "border-0 bg-transparent text-accent underline-offset-[.2em] enabled:hover:underline",
  quiet: "border-0 bg-transparent text-muted enabled:hover:text-foreground",
};

export type ButtonProps = ComponentPropsWithRef<"button"> & {
  variant?: keyof typeof variants;
  leading?: ReactNode;
  trailing?: ReactNode;
};

export function Button({
  variant = "primary",
  leading,
  trailing,
  type = "button",
  className = "",
  children,
  ...props
}: ButtonProps) {
  return (
    <button
      {...props}
      type={type}
      data-slot="button"
      data-variant={variant}
      className={`${variants[variant]} ${className}`.trim()}
    >
      {leading != null && (
        <span data-slot="leading" className="inline-flex shrink-0">
          {leading}
        </span>
      )}
      {children}
      {trailing != null && (
        <span data-slot="trailing" className="inline-flex shrink-0">
          {trailing}
        </span>
      )}
    </button>
  );
}
