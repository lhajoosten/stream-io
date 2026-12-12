const paths = {
  monitor: "M8 21h8M12 17v4M4 3h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V5q0-2 2-2Z",
  check: "m4.5 12 5 5 10-10",
  down: "m6 9 6 6 6-6",
};

export function Icon({ name, className = "size-4.5" }: { name: keyof typeof paths; className?: string }) {
  return (
    <svg
      className={`flex-none ${className}`}
      aria-hidden="true"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d={paths[name]} />
    </svg>
  );
}
