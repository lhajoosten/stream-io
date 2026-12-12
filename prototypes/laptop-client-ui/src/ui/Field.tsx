import type { ComponentPropsWithRef, ReactNode } from "react";

type FieldProps = ComponentPropsWithRef<"div"> & {
  htmlFor: string;
  label: ReactNode;
  labelClassName?: string;
  headerClassName?: string;
  action?: ReactNode;
  hint?: ReactNode;
};

export function Field({
  htmlFor,
  label,
  action,
  hint,
  children,
  className = "",
  headerClassName = "",
  labelClassName,
  ...props
}: FieldProps) {
  return (
    <div {...props} data-slot="field" className={`grid grid-cols-1 gap-2 ${className}`.trim()}>
      <div
        data-slot="field-header"
        className={`flex flex-wrap items-center justify-between gap-1 ${headerClassName}`.trim()}
      >
        <label className={labelClassName} htmlFor={htmlFor}>
          {label}
        </label>
        {action}
      </div>
      {children}
      {hint != null && (
        <small className="text-muted" id={`${htmlFor}-hint`} data-slot="field-hint">
          {hint}
        </small>
      )}
    </div>
  );
}
