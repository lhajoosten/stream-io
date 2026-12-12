import type { ComponentPropsWithRef, ReactNode } from "react";

type PanelProps = ComponentPropsWithRef<"section"> & {
  header?: ReactNode;
  footer?: ReactNode;
};

export function Panel({ header, footer, children, className = "", ...props }: PanelProps) {
  return (
    <section
      {...props}
      data-slot="panel"
      className={`min-w-0 rounded-[18px] border border-solid border-line bg-panel shadow-panel forced-colors:border-[ButtonText] ${className}`.trim()}
    >
      {header}
      {children}
      {footer}
    </section>
  );
}

export function PanelPair({ className = "", ...props }: ComponentPropsWithRef<"div">) {
  return (
    <div {...props} data-slot="panel-pair" className={`grid grid-cols-(--panel-pair) ${className}`.trim()} />
  );
}
