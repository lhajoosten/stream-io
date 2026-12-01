# First objective · Playable LAN game streaming

Deliver a playable remote gaming session on a local network between a Windows gaming host and a Windows laptop. Prioritize feasibility and an end-to-end video slice, then add the remaining channels and test the integrated experience. The Chief of Staff owns the milestone graph, task decomposition and acceptance.

## Environment and direction

The target host has an NVIDIA RTX 4080, AMD Ryzen 9 7900X and 64 GB RAM. Confirm host and laptop Windows builds, GPU and driver versions, decoder support, device access and LAN topology before making hardware claims. Record the actual target laptop configuration and whether the baseline uses Ethernet or Wi-Fi. The client must use hardware decoding for acceptance.

Start by evaluating Rust, DXGI Desktop Duplication or Windows Graphics Capture, Direct3D, NVENC or Media Foundation, WebRTC, WASAPI, Opus and native Windows input APIs as appropriate. Tauri, React and TypeScript are desktop interface candidates after feasibility. Compare against requirements using primary documentation and bounded experiments. Sunshine, Moonlight, Parsec and Steam Remote Play serve as technical references. Record actual architecture choices when justified.

## Acceptance

Prove all gates on the integrated candidate in the target Windows-to-Windows LAN environment. Before benchmark runs, record the representative game or repeatable workload, LAN baseline, display settings, codec settings, measurement window, frame cadence tolerance and drop/stall limits. Use representative motion and input in the baseline workload. The Chief of Staff approves these test parameters before seeing acceptance-run results. Report deviations and rerun after material method changes.

| Gate | Required result and evidence |
| --- | --- |
| Video | 1920 × 1080 host capture streamed and rendered in 60 FPS mode with measured client presentation cadence. Report captured, encoded, decoded, uniquely presented and dropped frames over time. Corroborate that encoding and decoding use hardware on the respective target device. |
| Latency | Target p95 of 50 ms or less for host capture initiation to corresponding client presentation. Correlate frame IDs and timestamps using a measured cross-machine clock offset with documented uncertainty, or use an independently calibrated method with equivalent boundaries. Record sample count, warm-up, sampling policy, estimator, uncertainty, missed frames and raw samples or a durable reproduction recipe. Describe whether presentation refers to a software marker or measured display output. Report any input-to-display measurement separately. If uncertainty prevents a conclusion against the target, leave the gate unverified. |
| Audio | Host game audio is audible on the laptop in the integrated session. Exercise start, sustained playback and teardown. Record observed dropouts and the method used to detect them. |
| Input | Authorized remote keyboard and mouse actions control the game. Demonstrate presses, releases and motion, including release cleanup on disconnect. |
| Session security | Paired devices establish an authenticated and encrypted session covering media and input/control. Independently demonstrate rejection of unpaired or revoked devices and record protocol, configuration and observed results. |
| Endurance | A continuous 60-minute representative gaming session with video, audio and input active meets the declared cadence, drop and stall limits. Record interruptions, crashes, resource trends and teardown. A reconnect or process restart invalidates the continuous run. |
| Reproduction | An independent verifier reproduces the protocol with the exact revision, hardware, driver, topology, run settings and measurement procedure recorded. Preserve the final result and supporting evidence. |

The initial objective excludes controller support, a polished UI, internet streaming and any cloud dependency. Connection recovery, broader device support and diagnostic presentation remain product capabilities for later prioritization. The initial spec requires disconnect input cleanup and a reliable LAN baseline.
