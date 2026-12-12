const paths = {
  monitor: "M8 21h8M12 17v4M4 3h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V5q0-2 2-2Z",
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
  warning: "M12 8v5M12 17v.1M2 18 10.4 4q1.6-2.6 3.2 0L22 18q1 2-1 2H3q-2 0-1-2Z",
  info: "M21.5 12a9.5 9.5 0 1 1-19 0 9.5 9.5 0 1 1 19 0ZM12 11v5M12 7.5v.1",
};

export function Icon({ name }: { name: keyof typeof paths }) {
  return (
    <svg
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
