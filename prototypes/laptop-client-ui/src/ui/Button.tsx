import type { ComponentPropsWithRef, ReactNode } from "react";

const variants = {
  primary: "action",
  secondary: "action secondary",
  link: "border-0 bg-transparent text-accent enabled:hover:underline",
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
