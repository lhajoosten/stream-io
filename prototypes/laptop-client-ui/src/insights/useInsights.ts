import { useMemo, useRef, useState } from "react";
import { Session, type Kind, type Sample, type Summary } from "./history";

// The rehearsal owns each session. The player supplies local samples only
// while mounted. Either role can confirm teardown, at most once.
export function useInsights() {
  const current = useRef<Session | null>(null);
  const [summary, setSummary] = useState<Summary | null>(null);

  const actions = useMemo(
    () => ({
      start(kind: Kind) {
        current.current = new Session(kind, performance.now());
        setSummary(null);
      },
      record(sample: Sample) {
        current.current?.record(sample, performance.now(), "scene");
      },
      inspect() {
        return current.current?.inspect(performance.now());
      },
      end(reason: string) {
        if (!current.current) return;
        setSummary(
          reason === "Cleanup unconfirmed" ? null : current.current.finish(reason, performance.now()),
        );
        current.current = null;
      },
      clear() {
        setSummary(null);
      },
    }),
    [],
  );

  return { ...actions, summary, hasSummary: summary !== null };
}

export type Insights = ReturnType<typeof useInsights>;
