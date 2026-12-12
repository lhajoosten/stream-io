import { createContext, useContext, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Button } from "../ui/Button";
import { Field } from "../ui/Field";
import { AccountError } from "./api";

const icons = {
  person: "M8 8a4 4 0 1 1 8 0 4 4 0 0 1-8 0ZM4 21a8 8 0 0 1 16 0",
  shield: "M12 2 3 6v6q0 7 9 10 9-3 9-10V6ZM8 12l3 3 5-6",
  lock: "M5 10h14q2 0 2 2v7q0 2-2 2H5q-2 0-2-2v-7q0-2 2-2Zm2 0V7a5 5 0 0 1 10 0v3M12 14v3",
  mail: "M4 5h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V7q0-2 2-2ZM2 7l10 7L22 7",
  eye: "M2 12Q12-4 22 12 12 28 2 12ZM9 12a3 3 0 1 1 6 0 3 3 0 1 1-6 0",
  hide: "M2 2l20 20M6 6Q3 9 2 12q6 10 14 6M10 5q7-1 12 7l-2 3",
  phone: "M7 2h10q2 0 2 2v16q0 2-2 2H7q-2 0-2-2V4q0-2 2-2ZM11 18h2",
  exit: "M11 3H4v18h7M9 12h12m-5-5 5 5-5 5",
  key: "M9 11a6 6 0 1 1 4 4l-3 3H7v3H3v-4Zm6-3h.1",
  arrow: "M4 12h16m-7-7 7 7-7 7",
  scan: "M8 3H3v5m13-5h5v5M3 16v5h5m8 0h5v-5M6 12h12",
};
export type SymbolName = keyof typeof icons;

export function SymbolIcon({ name }: { name: SymbolName }) {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.7"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d={icons[name]} />
    </svg>
  );
}

const inputs = {
  name: { label: "Display name", type: "text", icon: "person", autoComplete: "nickname", maxLength: 64 },
  email: { label: "Email address", type: "email", icon: "mail", autoComplete: "username", maxLength: 254 },
  password: {
    label: "Password",
    type: "password",
    icon: "lock",
    autoComplete: "current-password",
    maxLength: 128,
  },
  create: {
    label: "Create password",
    type: "password",
    icon: "lock",
    autoComplete: "new-password",
    maxLength: 128,
  },
  next: {
    label: "New password",
    type: "password",
    icon: "lock",
    autoComplete: "new-password",
    maxLength: 128,
  },
  confirm: {
    label: "Confirm password",
    type: "password",
    icon: "lock",
    autoComplete: "new-password",
    maxLength: 128,
  },
  otp: {
    label: "Authenticator code",
    type: "text",
    icon: "phone",
    autoComplete: "one-time-code",
    maxLength: 12,
  },
  backup: { label: "Recovery code", type: "password", icon: "key", autoComplete: "off", maxLength: 32 },
} as const;
type FieldName = keyof typeof inputs;

export function AccountField({
  field,
  initial,
  action,
}: {
  field: FieldName;
  initial?: string;
  action?: ReactNode;
}) {
  const id = useId();
  const [shown, show] = useState(false);
  const { label, type, icon, autoComplete, maxLength } = inputs[field];
  const hint = autoComplete === "new-password" && field !== "confirm";
  return (
    <Field
      className="account-field"
      htmlFor={id}
      label={label}
      action={action}
      hint={hint ? "Use 12 to 128 characters." : undefined}
    >
      <div className="account-input flex items-center gap-3 rounded-[11px] bg-panel pl-3.5 text-muted">
        <SymbolIcon name={icon} />
        <input
          id={id}
          type={shown ? "text" : type}
          name={field}
          required
          maxLength={maxLength}
          autoComplete={autoComplete}
          defaultValue={initial}
          spellCheck={false}
          autoCapitalize="none"
          aria-describedby={hint ? id + "-hint" : undefined}
          inputMode={field === "otp" ? "numeric" : undefined}
        />
        {type === "password" && (
          <Button
            variant="quiet"
            className="grid size-11 place-items-center rounded-lg"
            onClick={() => show(!shown)}
            aria-label={(shown ? "Hide " : "Show ") + label.toLowerCase()}
          >
            <SymbolIcon name={shown ? "hide" : "eye"} />
          </Button>
        )}
      </div>
    </Field>
  );
}

export type Read = (field: FieldName) => string;
export const FormProgress = createContext<((busy: boolean) => void) | null>(null);

function read(form: HTMLFormElement): Read {
  return (field) => {
    const input = form.elements.namedItem(field);
    if (!(input instanceof HTMLInputElement)) throw new AccountError("SERVICE_UNAVAILABLE");
    const value = input.value;
    if (field === "name" && !value.trim()) throw new AccountError("INVALID_NAME");
    if (field === "otp") {
      const code = value.replace(/\s/g, "");
      if (!/^\d{6}$/.test(code)) throw new AccountError("CODE_LENGTH");
      return code;
    }
    if (field === "create" || field === "next") {
      if (value.length < 12) throw new AccountError("SHORT_PASSWORD");
    }
    return field === "name" || field === "email" || field === "backup" ? value.trim() : value;
  };
}

export function Form({
  children,
  action,
  send,
  fail,
}: {
  children?: ReactNode;
  action: string;
  send: (get: Read, signal: AbortSignal) => Promise<void>;
  fail: (code: string) => boolean;
}) {
  const request = useRef<AbortController | null>(null);
  const progress = useContext(FormProgress);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const alert = useRef<HTMLParagraphElement>(null);
  useLayoutEffect(() => () => request.current?.abort(), []);
  useLayoutEffect(() => {
    if (error) alert.current?.focus();
  }, [error]);

  return (
    <form
      method="post"
      className="account-form"
      onSubmit={async (event) => {
        event.preventDefault();
        if (request.current) return;
        const task = new AbortController();
        request.current = task;
        setBusy(true);
        progress?.(true);
        setError("");
        try {
          await send(read(event.currentTarget), task.signal);
        } catch (reason) {
          if (task.signal.aborted) return;
          const failure = reason instanceof AccountError ? reason : new AccountError("SERVICE_UNAVAILABLE");
          if (!fail(failure.code)) setError(failure.message);
        } finally {
          if (!task.signal.aborted) {
            request.current = null;
            setBusy(false);
            progress?.(false);
          }
        }
      }}
    >
      <fieldset className="m-0 grid min-w-0 grid-cols-1 gap-[18px] border-0 p-0" disabled={busy}>
        {children}
        {error && (
          <p role="alert" ref={alert} tabIndex={-1}>
            {error}
          </p>
        )}
        <Button type="submit" trailing={<SymbolIcon name="arrow" />}>
          {busy ? "Working…" : action}
        </Button>
      </fieldset>
    </form>
  );
}
