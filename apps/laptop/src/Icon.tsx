const paths = {
  monitor: "M8 21h8M12 17v4M4 3h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V5q0-2 2-2Z",
  stopSharing: "M8 21h8M12 17v4M3 4Q2 4 2 6v9q0 2 2 2h13M8 3h12q2 0 2 2v10M2 2l20 20",
  laptop: "M4 16V6q0-2 2-2h12q2 0 2 2v10M4 16h16l2 3q0 1-1 1H3q-1 0-1-1Z",
  offline:
    "m3 3 18 18M2 9a17 17 0 0 1 5-2.7M11 5.6A17 17 0 0 1 22 9M5 13a11 11 0 0 1 6-2.3M16 11.4a11 11 0 0 1 3 1.6M9 17a5 5 0 0 1 6 0M12 20h.01",
  check: "m4.5 12 5 5 10-10",
  down: "m6 9 6 6 6-6",
  play: "M6 4q0-1 1-.5l13 8q1 .5 0 1l-13 8q-1 .5-1-.5Z",
  pause: "M8 5v14M16 5v14",
  close: "m6 6 12 12M6 18 18 6",
  retry: "M3 11a9 9 0 1 1 2.6 7.4M3 5v6h6",
  clock: "M21.5 12a9.5 9.5 0 1 1-19 0 9.5 9.5 0 1 1 19 0ZM12 6v6l4 2",
  flag: "M5 21V4c6-4 9 4 15 0v10c-6 4-9-4-15 0",
  activity: "M2 12h5l3-9 4 18 3-9h5",
  fullscreen: "M3 9V3h6m6 0h6v6M3 15v6h6m6 0h6v-6",
  exitFullscreen: "M3 9h6V3m6 0v6h6M3 15h6v6m6 0v-6h6",
  power: "M12 2v10M6.5 5.5a9 9 0 1 0 11 0",
  muted: "M3 9h4l5-4v14l-5-4H3ZM16 10l5 5m0-5-5 5",
  settings:
    "M9.8 2h4.4l.6 2.7 2 .9 2.5-1.1 2.2 3.8-2 1.8v3.8l2 1.8-2.2 3.8-2.5-1.1-2 .9-.6 2.7H9.8l-.6-2.7-2-.9-2.5 1.1-2.2-3.8 2-1.8v-3.8l-2-1.8 2.2-3.8 2.5 1.1 2-.9ZM15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0Z",
  experiment: "M9 3h6m-5 0v6L3.5 19q-1 2 1.5 2h14q2.5 0 1.5-2L14 9V3M7 14h10",
  gamepad:
    "M8 6h8c3 0 4 2 5 7l.8 4c.5 3-2.5 4-4.5 2l-3-3H9.7l-3 3c-2 2-5 1-4.5-2l.8-4c1-5 2-7 5-7ZM8 9v4m-2-2h4m5 1h.1m2-2h.1",
  warning: "M12 8v5M12 17v.1M2 18 10.4 4q1.6-2.6 3.2 0L22 18q1 2-1 2H3q-2 0-1-2Z",
  info: "M21.5 12a9.5 9.5 0 1 1-19 0 9.5 9.5 0 1 1 19 0ZM12 11v5M12 7.5v.1",
};

export function Icon({ name, className = "size-4.5" }: { name: keyof typeof paths; className?: string }) {
  return (
    <svg
      className={`flex-none ${className}`}
      aria-hidden="true"
      viewBox="0 0 24 24"
      fill={name === "play" ? "currentColor" : "none"}
      stroke="currentColor"
      strokeWidth={name === "pause" ? 4 : 1.8}
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d={paths[name]} />
    </svg>
  );
}
