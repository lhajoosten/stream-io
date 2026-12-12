import { requestLabel, stages, type Choice, type LiveResult, type Role } from "./live";

export function liveOutcome(result: LiveResult): [string, string] {
  switch (result.reason) {
    case "complete":
      return [
        "Live test complete",
        "Compare both results and confirm the moving counter was visible on the laptop.",
      ];
    case "failed":
    case "timeout": {
      const [title, advice] = stages[result.stage];
      const interrupted = result.reason === "timeout" ? `Time limit reached · ${title}` : title;
      if (result.recovery === "revoked") {
        return [
          "Access revoked on this device",
          `${interrupted}. Check pairing with the owner before starting a new test.`,
        ];
      }
      if (result.recovery === "unverified") {
        return [
          interrupted,
          "The original pairing or preset could not be verified. Check both devices and choose a new test only with fresh permission.",
        ];
      }
      return [interrupted, advice];
    }
    case "viewer":
      return ["Player disconnected", "The laptop player ended the test. Check the gaming PC result."];
    case "cancelled":
      return ["Test cancelled", "The local test stopped. End the test on the other device too."];
    case "launch":
      return ["Could not start the test", "Close other sessions and check local resources."];
    case "cleanup":
      return [
        "Cleanup unconfirmed",
        "Close this window. Stop both tests and verify the encoder, player and listener have closed before opening a new test.",
      ];
    case "halted":
      return [
        "Test result unavailable",
        "Stop the test on the other device and close this window before trying again.",
      ];
  }
}

export function liveMeasurements(role: Role, choice: Choice, result: LiveResult) {
  const laptop = role === "laptop";
  const report = result.reason === "complete" ? result : undefined;
  const at = "stage" in result ? result.stage : null;
  // Stop can overtake a pending result as well as a launch.
  const skipped = result.reason === "launch" || at === "approval";
  // The opening exchange precedes both codec launches. Later stages
  // interleave, so a failed transfer alone cannot confirm any picture.
  const unknown = skipped || at === "connection" ? "Not run" : "Unverified";
  const failure = result.reason === "timeout" ? "Timed out" : "Failed";
  const stage = (key: string, observed: string) => (report ? observed : at === key ? failure : unknown);
  const extra = {
    approval: "Local approval",
    setup: "Program setup",
    completion: "Final checks",
    save: "Save preset",
  } as const;
  const seconds = report?.elapsedUs ? report.elapsedUs / 1_000_000 : 0;
  return [
    ["Requested preset", requestLabel(report?.preset ?? choice.preset)],
    ["Requested video", "1920 × 1080 · 60 pictures/s"],
    ...(at && Object.hasOwn(extra, at) ? [[extra[at as keyof typeof extra], failure] as const] : []),
    ["Paired connection", stage("connection", "Confirmed")],
    ["Live encoding", stage("encode", laptop ? "Encoded pictures received" : "Completed")],
    ["Transfer", stage("transfer", `${report?.frames} of 900 source ticks`)],
    [
      "Decode",
      stage("decode", laptop ? `${report?.frames} verified · 1920 × 1080` : "Laptop acknowledged completion"),
    ],
    ["Software presentation", report && laptop ? `${report.paints} of ${report.frames} painted` : unknown],
    [
      "Distinct paint rate",
      report?.paints && seconds ? `${(report.paints / seconds).toFixed(2)} paints/s` : unknown,
    ],
    [
      "Measured payload rate",
      report && seconds ? `${((report.bytes * 8) / seconds / 1_000_000).toFixed(3)} Mbps` : unknown,
    ],
    ["Laptop test interval", seconds ? `${seconds} s` : unknown],
    ["Hardware, display rate and latency", "Unverified"],
  ] as const;
}
