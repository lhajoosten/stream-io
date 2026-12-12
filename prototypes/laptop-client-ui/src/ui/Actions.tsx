import type { ComponentPropsWithRef } from "react";

const layouts = {
  row: "flex flex-wrap items-center gap-2.5",
  stack: "grid grid-cols-1 gap-[18px]",
};

type ActionsProps = ComponentPropsWithRef<"div"> & { variant?: keyof typeof layouts };

export function Actions({ variant = "row", className = "", ...props }: ActionsProps) {
  return (
    <div
      {...props}
      data-slot="actions"
      data-variant={variant}
      className={`[&[hidden]]:hidden ${layouts[variant]} ${className}`.trim()}
    />
  );
}
