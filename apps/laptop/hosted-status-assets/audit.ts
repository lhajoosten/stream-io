interface AuditWebView {
  addEventListener(type: "message", listener: (event: MessageEvent<unknown>) => void): void;
}

const states = ["ready", "playing"] as const;
type PreviewState = (typeof states)[number];

const labels = Object.freeze({
  ready: "Received fixed preview ready",
  playing: "Received fixed preview playing",
});
const accepted = new Set<PreviewState>();

const audit = document.getElementById("audit");
const listener = document.getElementById("audit-listening");

const local =
  location.origin === "https://tauri.localhost" &&
  ["/", "/index.html"].includes(location.pathname) &&
  !location.search &&
  !location.hash;

function displayStatus(data: unknown, list: HTMLElement) {
  if (
    !data ||
    typeof data !== "object" ||
    Array.isArray(data) ||
    Object.keys(data).length !== 2 ||
    !Object.hasOwn(data, "type") ||
    !Object.hasOwn(data, "state")
  ) {
    return;
  }
  const { type, state } = data as Record<string, unknown>;
  if (
    type !== "streamio.fixed-preview.status" ||
    (state !== "ready" && state !== "playing") ||
    state !== states[accepted.size]
  ) {
    return;
  }
  accepted.add(state);
  const item = document.createElement("li");
  item.textContent = labels[state];
  item.setAttribute("aria-label", labels[state]);
  list.append(item);
}

const webview = local && (window as Window & { chrome?: { webview?: AuditWebView } }).chrome?.webview;

if (local && audit && listener && webview) {
  // Reject malformed input before enabling the display audit. No status
  // request, WebView postMessage, IPC call, or in-page command is used.
  for (const invalid of [
    null,
    "playing",
    { type: "streamio.fixed-preview.status", state: "playing" },
    { type: "streamio.fixed-preview.status", state: "ready", command: "start" },
    { type: "streamio.fixed-preview.status", state: "unrecognized" },
  ]) {
    displayStatus(invalid, audit);
  }
  if (audit.childElementCount !== 0) throw new Error("Status validation failed.");
  webview.addEventListener("message", (event) => {
    displayStatus(event.data, audit);
  });
  listener.hidden = false;
}
