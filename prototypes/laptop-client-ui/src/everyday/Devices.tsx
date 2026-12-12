// A diagram, never a preview of either screen.
export function Devices({ paired = false, hero = false }: { paired?: boolean; hero?: boolean }) {
  return (
    <svg
      className={`m-auto block h-auto w-full forced-color-adjust-none ${hero ? "max-w-100 max-[781px]:max-w-60 max-[521px]:max-w-48" : "max-w-64"}`}
      viewBox="0 0 360 160"
      aria-hidden="true"
    >
      <defs>
        <linearGradient id="ep-sky" x2="0.4" y2="1">
          <stop stopColor="var(--zenith)" />
          <stop offset=".54" stopColor="var(--sky)" />
          <stop offset="1" stopColor="var(--horizon)" />
        </linearGradient>
        <linearGradient id="ep-case" x2=".95" y2=".65">
          <stop stopColor="var(--horizon)" />
          <stop offset="1" stopColor="var(--peaks)" />
        </linearGradient>
      </defs>
      <ellipse cx="187" cy="142" rx="164" ry="7" fill="var(--shadow)" />
      <g fill="url(#ep-case)" stroke="var(--shore)">
        <path d="M238 103h27l4 24h21q5 0 5 5h-87q0-5 5-5h21Z" />
        <rect x="163" y="12" width="177" height="103" rx="8" />
      </g>
      <rect x="167" y="16" width="169" height="94" rx="5" fill="var(--forest)" />
      <rect x="170" y="19" width="163" height="88" rx="3" fill="url(#ep-sky)" />
      <circle cx="284" cy="58" r="20" fill="var(--sun)" />
      <path d="m170 66 40-24 34 29 10-7 12 9 44-14 23 14v33H170Z" fill="var(--peaks)" />
      <path d="m170 55 27 9 5-3 25 15 13-7 21 15 72-20v40H170Z" fill="var(--ridge)" />
      <path d="M170 76q34-9 85 12l78-12v30H170Z" fill="var(--shore)" />
      <path d="M170 83q71 16 163 9v15H170Z" fill="var(--forest)" />
      <path
        d="M31 135V60q0-6 6-6h113q6 0 6 6v75"
        fill="var(--forest)"
        stroke="url(#ep-case)"
        strokeWidth="2"
      />
      <path d="M36 60h115v70H36Z" fill="url(#ep-sky)" />
      <path d="m36 102 20-12 12 9 29-19 33 23 21-7v34H36Z" fill="var(--peaks)" />
      <path d="m36 113 40-11 22 7 28-14 25 13v22H36Z" fill="var(--ridge)" />
      <path d="M36 102q47 19 115 16v12H36Z" fill="var(--shore)" />
      <path d="M18 134h151q0 8-11 8H29q-11 0-11-8Z" fill="url(#ep-case)" stroke="var(--shore)" />
      <path d="M78 135h31l-4 3H82Z" fill="var(--shore)" />
      <path
        d="M92 48V35q0-9 10-9h54"
        stroke="var(--accent)"
        strokeWidth="2"
        strokeDasharray={paired ? undefined : "4 5"}
        fill="none"
      />
      {paired && (
        <g transform="translate(125 26)">
          <circle r="13" fill="var(--accent)" />
          <path d="m-6 0 4 4 8-9" stroke="var(--on-accent)" strokeWidth="2.5" fill="none" />
        </g>
      )}
    </svg>
  );
}
