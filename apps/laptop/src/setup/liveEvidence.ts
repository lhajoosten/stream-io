import {
  presenters,
  requestLabel,
  stages,
  type Choice,
  type LiveResult,
  type Operation,
  type Role,
} from "./live";

export const interruptedSteps = {
  encoder_read: "reading from the encoder",
  encoder_drain: "waiting for the encoder to finish",
  send: "sending data to the laptop",
  ack: "waiting for a picture acknowledgement",
  drain_ack: "waiting for the final playback acknowledgement",
  receive: "receiving data from the gaming PC",
  reply: "sending an acknowledgement",
  decoder_write: "waiting for room in the decoder or sending it data",
  decoder_drain: "waiting for the decoder to finish or checking the final playback result",
  close: "finishing the closing exchange",
} satisfies Record<Operation, string>;

const confirmedSteps = {
  encoder_read: "Encoder output read",
  encoder_drain: "Encoder finished",
  send: "Data sent",
  ack: "Picture acknowledgement received",
  drain_ack: "Final playback acknowledgement received",
  receive: "Data received",
  reply: "Acknowledgement sent",
  decoder_write: "Decoder pipe write completed",
  decoder_drain: "Decoder finished",
} satisfies Record<Exclude<Operation, "close">, string>;

const limits = {
  inactivity: "5-second inactivity limit reached",
  total: "30-second total limit reached",
  socket: "Network operation timed out",
};

export function liveOutcome(result: LiveResult): [string, string] {
  switch (result.reason) {
    case "complete":
      return [
        "Live test complete",
        "Compare both results and confirm the moving counter was visible on the laptop.",
      ];
    case "failed":
    case "timeout":
      return interruptedOutcome(result);
    case "d3d11_unavailable":
    case "d3d11_device_lost":
      return [
        result.reason === "d3d11_device_lost" ? "D3D11 device lost" : "D3D11 playback unavailable",
        "Check the laptop’s graphics adapter and driver. The player did not switch modes. To test GDI, go back to presets and start a new test with fresh approval on both devices.",
      ];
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

type Interrupted = Extract<LiveResult, { reason: "failed" | "timeout" }>;

function interruptedOutcome(result: Interrupted): [string, string] {
  const [title, advice] = stages[result.stage];
  const { observation } = result;
  const interrupted = observation?.limit
    ? limits[observation.limit]
    : result.reason === "timeout"
      ? `Time limit reached · ${title}`
      : title;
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
  return interruptedAdvice(interrupted, advice, observation);
}

function interruptedAdvice(
  interrupted: string,
  advice: string,
  observation: Interrupted["observation"],
): [string, string] {
  if (observation?.limit === "total") {
    return [
      interrupted,
      "Transfer and closing share one time limit, even when pictures keep moving. Compare both results and check for other heavy workloads before a new test.",
    ];
  }
  if (observation?.limit === "socket") {
    return [
      interrupted,
      "Compare both results and check the private LAN. The cause of the delay is unknown.",
    ];
  }
  return interruptedStepAdvice(interrupted, advice, observation?.step);
}

function interruptedStepAdvice(
  interrupted: string,
  advice: string,
  step: Operation | undefined,
): [string, string] {
  if (step === "drain_ack") {
    return [
      interrupted,
      "Check the laptop result for a decode timeout. The gaming PC can’t tell why playback wasn’t confirmed.",
    ];
  }
  if (step === "decoder_drain" || step === "decoder_write") {
    return [
      interrupted,
      "A completed write doesn’t confirm playback. The gaming PC may report waiting for that confirmation. Compare both results. The cause is unknown.",
    ];
  }
  if (step === "ack") {
    return [
      interrupted,
      "Check the laptop result for a playback delay. The wait alone cannot identify the cause.",
    ];
  }
  return [interrupted, advice];
}

type MeasurementContext = {
  role: Role;
  choice: Choice;
  report: Complete | undefined;
  observation: Interrupted["observation"];
  stage: string | null;
  unknown: string;
  failure: string;
};

export function liveMeasurements(role: Role, choice: Choice, result: LiveResult) {
  const at = "stage" in result ? result.stage : null;
  // Stop can overtake a pending result as well as a launch. The opening
  // exchange precedes both codec launches; later stages interleave.
  const skipped = result.reason === "launch" || at === "approval";
  const context: MeasurementContext = {
    role,
    choice,
    report: result.reason === "complete" ? result : undefined,
    observation: "observation" in result ? result.observation : null,
    stage: at,
    unknown: skipped || at === "connection" ? "Not run" : "Unverified",
    failure: result.reason === "timeout" ? "Timed out" : "Failed",
  };
  return [
    ...requestRows(context),
    ...stageRows(context),
    ...presentationRows(context),
    ...trafficRows(context),
    ["Screen FPS and display latency", "Unverified"],
  ] as const;
}

function requestRows({ role, choice, report, observation, stage, failure }: MeasurementContext) {
  const extra = {
    approval: "Local approval",
    setup: "Program setup",
    completion: "Final checks",
    save: "Save preset",
  } as const;
  return [
    ["Requested preset", requestLabel(report?.preset ?? choice.preset)],
    ["Requested video", "1920 × 1080 · 60 pictures/s"],
    ...(role === "laptop" ? [["Requested player", presenters[choice.presenter]] as const] : []),
    ...(observation
      ? ([
          [
            "Last confirmed local step",
            observation.last ? confirmedSteps[observation.last] : "Paired connection",
          ],
          ["Other device’s result", "Unverified"],
        ] as const)
      : []),
    ...(stage && Object.hasOwn(extra, stage) ? [[extra[stage as keyof typeof extra], failure] as const] : []),
  ] as const;
}

function stageRows(context: MeasurementContext) {
  const { role, report, observation, stage: at, failure, unknown } = context;
  const stage = (key: string, observed: string) => (report ? observed : at === key ? failure : unknown);
  const laptop = role === "laptop";
  return [
    ["Paired connection", observation ? "Confirmed" : stage("connection", "Confirmed")],
    ["Live encoding", stage("encode", laptop ? "Encoded pictures received" : "Completed")],
    ["Transfer", stage("transfer", `${report?.frames} of 900 source ticks`)],
    [
      "Decode",
      stage("decode", laptop ? `${report?.frames} verified · 1920 × 1080` : "Laptop acknowledged completion"),
    ],
  ] as const;
}

function presentationRows({ role, choice, report, unknown }: MeasurementContext) {
  const gpu = (report?.presentation?.presenter ?? choice.presenter) === "d3d11";
  const count = report?.presentation?.count;
  const seconds = report?.elapsedUs ? report.elapsedUs / 1_000_000 : 0;
  const labels = presentationLabels(role, gpu);
  return [
    [labels.count, presentationCount(report, gpu, unknown)],
    [labels.rate, count && seconds ? presentationRate(count, seconds, gpu) : unknown],
    ...(role === "laptop" && report ? activePresentationRows(report, gpu) : []),
  ] as const;
}

function presentationCount(report: Complete | undefined, gpu: boolean, unknown: string) {
  const count = report?.presentation?.count;
  return report && count ? `${count} of ${report.frames} ${gpu ? "accepted" : "painted"}` : unknown;
}

function presentationLabels(role: Role, gpu: boolean) {
  if (role === "host") return { count: "Laptop presentation", rate: "Presentation rate" };
  return gpu
    ? { count: "DXGI submissions", rate: "Submission rate · full test" }
    : { count: "Software presentation", rate: "Paint rate · full test" };
}

function activePresentationRows(report: Complete, gpu: boolean) {
  const { count, activeUs, gapUs } = report.presentation ?? {};
  return [
    [
      gpu ? "Active submission rate" : "Active paint rate",
      count && activeUs ? presentationRate(count - 1, activeUs / 1_000_000, gpu) : "Unavailable",
    ],
    [gpu ? "Submission gap p95" : "Paint gap p95", ms(gapUs)],
  ] as const;
}

function presentationRate(pictures: number, span: number, gpu: boolean) {
  return `${(pictures / span).toFixed(2)} ${gpu ? "submissions" : "paints"}/s`;
}

function trafficRows({ role, report, unknown }: MeasurementContext) {
  const seconds = report?.elapsedUs ? report.elapsedUs / 1_000_000 : 0;
  const engine = report?.engine;
  return [
    [
      "Measured payload rate",
      report && seconds ? `${((report.bytes * 8) / seconds / 1_000_000).toFixed(3)} Mbps` : unknown,
    ],
    ["Laptop test interval", seconds ? `${seconds} s` : unknown],
    ...(report
      ? [
          [
            role === "laptop" ? "GPU video decode" : "GPU video encode",
            engine ? `${engine.active} of ${engine.samples} samples active` : "Unavailable",
          ] as const,
        ]
      : []),
  ] as const;
}

function ms(us: number | null | undefined) {
  return us == null ? "Unavailable" : `${(us / 1000).toFixed(3)} ms`;
}

type Complete = Extract<LiveResult, { reason: "complete" }>;

export function dxgiMeasurements({ count, dxgi }: NonNullable<Complete["presentation"]>) {
  return [
    ["Matched video presents", dxgi ? `${dxgi.observed} of ${count} accepted` : "Unavailable"],
    ["Valid gaps", dxgi?.intervals.toString() ?? "Unavailable"],
    [
      "Refresh gap p95",
      dxgi?.intervals
        ? `${dxgi.refreshP95} refresh ${dxgi.refreshP95 === 1 ? "period" : "periods"}`
        : "Unavailable",
    ],
    ["Slot wait p95", ms(dxgi?.waitUs)],
  ] as const;
}

export function connectionMeasurements({ network, retransmittedBytes, tcpRttUs }: Complete) {
  return [
    ["Picture exchange latency p95", ms(network?.exchangeUs)],
    ["Decoder handoff p95", ms(network?.handoffUs)],
    ["Send gap p95", ms(network?.sendGapUs)],
    ["Arrival gap p95", ms(network?.arrivalGapUs)],
    ["Arrival jitter p95", ms(network?.jitterUs)],
    ["Local TCP RTT snapshot", ms(tcpRttUs)],
    ["Local TCP bytes retransmitted", retransmittedBytes?.toString() ?? "Unavailable"],
    ["Packet loss (%)", "Unavailable"],
  ] as const;
}
