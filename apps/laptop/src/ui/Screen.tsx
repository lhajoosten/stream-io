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
      className={
        variant === "shell"
          ? `shell mx-auto w-[min(1240px,100%-2*var(--gutter))] pb-8 ${className}`.trim()
          : className
      }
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

export function Brand({ variant = "default" }: { variant?: "default" | "hero" }) {
  const hero = variant === "hero";
  const size = hero
    ? "text-[clamp(21px,1.8cqw,30px)] @max-[781px]/entry:text-[19px]"
    : "text-[22px] max-[781px]:text-[19px] max-[361px]:text-base/[normal]";
  const fill = hero ? "bg-light @max-[781px]/entry:bg-accent" : "bg-accent";
  return (
    <span
      className={`brand flex items-center gap-3.25 font-[720] tracking-[-.04em] max-[781px]:gap-2.25 ${size}`}
      data-slot="brand"
    >
      <span className="brand-mark flex -skew-x-15 items-center gap-1 max-[781px]:gap-0.75" aria-hidden="true">
        {["h-4", "h-6.5", "h-5"].map((height) => (
          <i
            key={height}
            className={`w-1.25 rounded-sm max-[781px]:w-1 forced-colors:bg-[Highlight] ${height} ${fill}`}
          />
        ))}
      </span>
      Stream I/O
    </span>
  );
}
