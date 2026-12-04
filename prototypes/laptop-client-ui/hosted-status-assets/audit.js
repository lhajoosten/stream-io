const audit = document.getElementById("audit");
const listener = document.getElementById("audit-listening");
const states = ["ready", "playing"];
const labels = Object.freeze({
  ready: "Received fixed preview ready",
  playing: "Received fixed preview playing",
});
const accepted = new Set();

const local =
  location.origin === "https://tauri.localhost" &&
  ["/", "/index.html"].includes(location.pathname) &&
  !location.search &&
  !location.hash;

function displayStatus(data) {
  if (
    !data ||
    typeof data !== "object" ||
    Array.isArray(data) ||
    Object.keys(data).length !== 2 ||
    !Object.hasOwn(data, "type") ||
    !Object.hasOwn(data, "state") ||
    data.type !== "streamio.fixed-preview.status" ||
    !states.includes(data.state) ||
    data.state !== states[accepted.size]
  ) {
    return;
  }
  accepted.add(data.state);
  const item = document.createElement("li");
  item.textContent = labels[data.state];
  item.setAttribute("aria-label", labels[data.state]);
  audit.append(item);
}

if (local && audit && listener && window.chrome?.webview) {
  // Reject malformed input before enabling the display audit. No status
  // request, WebView postMessage, IPC call, or in-page command is used.
  for (const invalid of [
    null,
    "playing",
    { type: "streamio.fixed-preview.status", state: "playing" },
    { type: "streamio.fixed-preview.status", state: "ready", command: "start" },
    { type: "streamio.fixed-preview.status", state: "unrecognized" },
  ]) {
    displayStatus(invalid);
  }
  if (audit.childElementCount !== 0) throw new Error("Status validation failed.");
  window.chrome.webview.addEventListener("message", (event) => {
    displayStatus(event.data);
  });
  listener.hidden = false;
}
