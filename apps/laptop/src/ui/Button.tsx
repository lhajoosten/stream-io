import type { ComponentPropsWithRef, ReactNode } from "react";

const action =
  "action group/button flex max-w-full items-center justify-center gap-2.25 rounded-[10px] border disabled:cursor-not-allowed disabled:bg-surface disabled:text-muted";
const sizes = {
  default: "min-h-11.5 px-4 py-2.5 text-sm/[normal]",
  compact: "min-h-10 px-3 py-2 text-sm/[normal]",
  account: "min-h-12 w-full px-4 py-2.5 text-[15px]",
  custom: "",
};

const variants = {
  primary: `${action} border-transparent bg-accent font-[650] text-on-accent enabled:hover:bg-hover`,
  secondary: `${action} border-line bg-panel font-[560] text-foreground enabled:hover:border-muted enabled:hover:bg-surface`,
  link: "border-0 bg-transparent text-accent underline-offset-[.2em] enabled:hover:underline",
  plain: "",
  quiet: "border-0 bg-transparent text-muted enabled:hover:text-foreground",
};

export type ButtonProps = ComponentPropsWithRef<"button"> & {
  variant?: keyof typeof variants;
  size?: keyof typeof sizes;
  leading?: ReactNode;
  trailing?: ReactNode;
};

export function Button({
  variant = "primary",
  size = "default",
  leading,
  trailing,
  type = "button",
  className = "",
  children,
  ...props
}: ButtonProps) {
  const isAction = variant === "primary" || variant === "secondary";
  const slot = isAction ? "inline-flex shrink-0 *:size-4" : "inline-flex shrink-0";
  return (
    <button
      {...props}
      type={type}
      data-slot="button"
      data-variant={variant}
      className={`${variants[variant]} ${isAction ? sizes[size] : ""} ${className}`.trim()}
    >
      {leading != null && (
        <span data-slot="leading" className={slot}>
          {leading}
        </span>
      )}
      {children}
      {trailing != null && (
        <span data-slot="trailing" className={`${slot} group-aria-expanded/button:rotate-180`}>
          {trailing}
        </span>
      )}
    </button>
  );
}
