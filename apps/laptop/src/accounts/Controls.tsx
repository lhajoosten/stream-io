import { createContext, useContext, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Button } from "../ui/Button";
import { Field } from "../ui/Field";
import { AccountError } from "./api";

const feedback =
  "rounded-md border-l-3 border-accent bg-panel px-3.75 py-2.5 text-[15px] leading-[1.56] text-foreground";
export const stepGrid = "grid min-w-0 grid-cols-1 gap-4.5 [@media(max-height:800px)]:gap-3";

export function AccountLink({
  onClick,
  children,
  compact = false,
}: {
  onClick: () => void;
  children: ReactNode;
  compact?: boolean;
}) {
  return (
    <Button
      variant="link"
      className={`min-h-7 justify-self-center rounded-sm font-[580] forced-colors:underline ${compact ? "text-sm/normal" : "text-[15px]"}`}
      onClick={onClick}
    >
      {children}
    </Button>
  );
}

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

export function SymbolIcon({ name, className = "size-4.5" }: { name: SymbolName; className?: string }) {
  return (
    <svg
      className={`flex-none ${className}`}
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

// Native focus scrolling can leave the hint below the viewport at high zoom.
function revealRetry(field: HTMLDivElement | null) {
  field?.scrollIntoView({ block: "nearest" });
}

function retryDescription(hint: string | undefined, id: string, described: boolean, retryId?: string) {
  if (hint) return id + "-hint";
  return described ? retryId : undefined;
}

function PasswordToggle({
  shown,
  show,
  label,
}: {
  shown: boolean;
  show: (value: boolean) => void;
  label: string;
}) {
  return (
    <Button
      variant="quiet"
      className="grid size-11 place-items-center rounded-lg"
      onClick={() => show(!shown)}
      aria-label={(shown ? "Hide " : "Show ") + label.toLowerCase()}
    >
      <SymbolIcon name={shown ? "hide" : "eye"} />
    </Button>
  );
}

function fieldHint(field: FieldName) {
  return inputs[field].autoComplete === "new-password" && field !== "confirm"
    ? "Use 12 to 128 characters."
    : undefined;
}

export function AccountField({
  field,
  initial,
  action,
  retry,
}: {
  field: FieldName;
  initial?: string;
  action?: ReactNode;
  retry?: { id: string; clear: () => void };
}) {
  const id = useId();
  const [shown, show] = useState(false);
  const [describeRetry, setDescribeRetry] = useState(false);
  const { label, type, icon, autoComplete, maxLength } = inputs[field];
  const hint = fieldHint(field);
  return (
    <Field
      headerClassName="min-h-7"
      labelClassName="text-sm/normal font-[620]"
      htmlFor={id}
      label={label}
      action={action}
      hint={hint}
    >
      <div
        className="flex items-center gap-3 rounded-[11px] border border-[color-mix(in_srgb,var(--muted)_24%,var(--line))] bg-panel pl-3.5 text-muted
          focus-within:outline-3 focus-within:outline-offset-3 focus-within:outline-focus forced-colors:border-[ButtonText]"
      >
        <SymbolIcon name={icon} />
        <input
          className={`h-12.25 min-w-0 flex-1 pr-2.5 text-foreground outline-none ${field === "otp" ? "text-[22px] tracking-[.26em] tabular-nums" : ""}`}
          id={id}
          type={shown ? "text" : type}
          name={field}
          required
          maxLength={maxLength}
          autoComplete={autoComplete}
          defaultValue={initial}
          spellCheck={false}
          autoCapitalize="none"
          autoFocus={!!retry}
          aria-invalid={retry ? true : undefined}
          aria-details={describeRetry ? undefined : retry?.id}
          aria-describedby={retryDescription(hint, id, describeRetry, retry?.id)}
          // The live region announces the rejection. Read it on focus only when returning.
          onBlur={retry ? () => setDescribeRetry(true) : undefined}
          onChange={retry?.clear}
          inputMode={field === "otp" ? "numeric" : undefined}
        />
        {type === "password" && <PasswordToggle shown={shown} show={show} label={label} />}
      </div>
    </Field>
  );
}

export type Read = (field: FieldName) => string;
export const FormProgress = createContext<((busy: boolean) => void) | null>(null);

function validateCode(value: string): string {
  const code = value.replace(/\s/g, "");
  if (!/^\d{6}$/.test(code)) throw new AccountError("CODE_LENGTH");
  return code;
}

function validateValue(field: FieldName, value: string): string {
  if (field === "name" && !value.trim()) throw new AccountError("INVALID_NAME");
  if (field === "otp") {
    return validateCode(value);
  }
  if (field === "backup" && !value.trim()) throw new AccountError("MISSING_BACKUP_CODE");
  if (field === "create" || field === "next") {
    if (value.length < 12) throw new AccountError("SHORT_PASSWORD");
  }
  return field === "name" || field === "email" || field === "backup" ? value.trim() : value;
}

function read(form: HTMLFormElement): Read {
  return (field) => {
    const input = form.elements.namedItem(field);
    if (!(input instanceof HTMLInputElement)) throw new AccountError("SERVICE_UNAVAILABLE");
    return validateValue(field, input.value);
  };
}

export function CodeForm({
  field,
  action,
  send,
  fail,
}: {
  field: "otp" | "backup";
  action: string;
  send: (code: string, signal: AbortSignal) => Promise<void>;
  fail: (code: string) => boolean;
}) {
  const retryId = useId();
  const [attempt, setAttempt] = useState(0);
  const [message, setMessage] = useState("");
  return (
    <Form
      action={action}
      send={(get, signal) => send(get(field), signal)}
      fail={(code, detail) => {
        const rejected =
          field === "otp"
            ? code === "CODE_LENGTH" || code === "INVALID_CODE"
            : code === "MISSING_BACKUP_CODE" || code === "INVALID_BACKUP_CODE";
        if (!rejected) return fail(code);
        // A fresh field clears the code and resets recovery-code visibility.
        setAttempt((previous) => previous + 1);
        setMessage(detail);
        return true;
      }}
    >
      <div ref={message ? revealRetry : undefined} className="grid grid-cols-1 gap-2">
        <AccountField
          key={attempt}
          field={field}
          retry={message ? { id: retryId, clear: () => setMessage("") } : undefined}
        />
        {/* Keep one live region mounted. Number attempts so consecutive failures sound distinct. */}
        <small id={retryId} aria-live="polite" aria-atomic="true" className={message ? feedback : "sr-only"}>
          {message ? `Attempt ${attempt}. ${message}` : ""}
        </small>
      </div>
    </Form>
  );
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
  fail: (code: string, message: string) => boolean;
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
          if (!fail(failure.code, failure.message)) setError(failure.message);
        } finally {
          if (!task.signal.aborted) {
            request.current = null;
            setBusy(false);
            progress?.(false);
          }
        }
      }}
    >
      <fieldset className={stepGrid} disabled={busy}>
        {children}
        {error && (
          <p
            role="alert"
            ref={alert}
            tabIndex={-1}
            className={`${feedback} focus:outline-3 focus:outline-offset-3 focus:outline-focus`}
          >
            {error}
          </p>
        )}
        <Button size="account" type="submit" trailing={<SymbolIcon name="arrow" />}>
          {busy ? "Working…" : action}
        </Button>
      </fieldset>
    </form>
  );
}
