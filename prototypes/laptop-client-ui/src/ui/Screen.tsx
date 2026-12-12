import type { ComponentPropsWithRef, ReactNode } from "react";

type ScreenProps = ComponentPropsWithRef<"main"> & {
  variant?: "shell" | "full";
  header?: ReactNode;
  footer?: ReactNode;
};

export function Screen({
  variant = "shell",
  header,
  footer,
  children,
  className = "",
  onKeyDownCapture,
  ...props
}: ScreenProps) {
  return (
    <main
      {...props}
      data-slot="screen"
      className={variant === "shell" ? `shell ${className}`.trim() : className}
      onKeyDownCapture={(event) => {
        // A held activation key must not activate a new control after focus moves.
        // Full-page forms still accept repeated spaces in text fields.
        if (event.repeat && (event.key === "Enter" || (variant === "shell" && event.key === " "))) {
          event.preventDefault();
        }
        onKeyDownCapture?.(event);
      }}
    >
      {header}
      {children}
      {footer}
    </main>
  );
}

export function Brand() {
  return (
    <span className="brand" data-slot="brand">
      <span className="brand-mark" aria-hidden="true">
        <i className="h-4" />
        <i className="h-[26px]" />
        <i className="h-5" />
      </span>
      Stream I/O
    </span>
  );
}
