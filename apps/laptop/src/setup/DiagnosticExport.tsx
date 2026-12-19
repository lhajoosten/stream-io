import { useState } from "react";
import { bridge } from "./bridge";
import { Button } from "./Controls";

const failed = "Couldn’t export diagnostics. Check pairing and available disk space.";

function describe(reply: unknown) {
  if (!Array.isArray(reply) || (reply.length !== 3 && reply.length !== 4)) return failed;
  const [total, paired, stamp, separate = 0] = reply;
  if (!validExportCounts(reply, total, paired, stamp, separate)) return failed;
  if (!total && !separate) return "No saved trials for this pair yet. Enable collection on both devices.";
  const missing = total - paired;
  const summary = total ? `${paired} of ${total} runs paired. ` : "";
  const extra = separate ? `${separate} host-only reports. ` : "";
  return `${summary}${extra}${missing ? `${missing} missing host reports. ` : ""}Saved to %LOCALAPPDATA%\\StreamIO\\Diagnostics\\Stream-IO-${stamp}.zip`;
}

function validExportCounts(reply: unknown[], total: number, paired: number, stamp: number, separate: number) {
  return (
    reply.every(Number.isSafeInteger) &&
    total >= 0 &&
    total <= 20 &&
    paired >= 0 &&
    paired <= total &&
    separate >= 0 &&
    separate <= 20 &&
    stamp >= 0
  );
}

export function DiagnosticExport({ host = false }: { host?: boolean }) {
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  async function save() {
    setBusy(true);
    try {
      setMessage(describe(await bridge?.invoke(host ? "desktop_host_export" : "desktop_export")));
    } catch {
      setMessage(failed);
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="space-y-1">
      <Button variant="secondary" disabled={busy} onClick={() => void save()}>
        {busy ? "Exporting…" : host ? "Save host ZIP" : "Export diagnostics ZIP"}
      </Button>
      {message && (
        <p role="status" className="text-sm break-all select-text">
          {message}
        </p>
      )}
    </div>
  );
}
