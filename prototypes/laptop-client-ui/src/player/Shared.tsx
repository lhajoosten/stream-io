import type { Reason } from ".";

export function TestStages({ reason }: { reason?: Reason }) {
  const failed =
    reason === "Host unavailable"
      ? 0
      : reason === "Software fallback"
        ? 1
        : reason === "Presentation stalled"
          ? 3
          : -1;
  return (
    <section className="sp-stages grid content-center p-(--sp-pad)" aria-label="LAN test stages">
      <h2>LAN test</h2>
      <dl>
        {["Connection", "Encoding", "Decoding", "Presentation"].map((stage, i) => (
          <div key={stage} className="flex flex-wrap justify-between gap-1 py-2">
            <dt>{stage}</dt>
            <dd>
              {i === failed ? (
                <strong>Failed (simulated)</strong>
              ) : failed >= 0 && i > failed ? (
                "Not run"
              ) : (
                "Unverified"
              )}
            </dd>
          </div>
        ))}
      </dl>
      <p>Stream resolution and distinct frame rate unavailable. No profile recommendation.</p>
    </section>
  );
}

export function guardRepeat(event: React.KeyboardEvent) {
  if (event.repeat && (event.key === "Enter" || event.key === " ")) event.preventDefault();
}

export function guardDoubleClick(event: React.MouseEvent) {
  if (event.detail > 1) {
    event.preventDefault();
    event.stopPropagation();
  }
}
