# Reproduce a streaming problem without both PCs

Start with the portable run. If it passes but an encoder exits, run the host probe alone. For long readbacks run the laptop probe alone. Reserve paired sessions for the [installed comparison](../../docs/measurement/live-diagnostics.md#compare-installed-desktop-sessions). A simulation cannot qualify the hardware.

## Run locally or in CI

From the repository root on Linux or WSL with the [portable prerequisites](../../CONTRIBUTING.md#verify-the-change), run

```sh
cargo fetch --locked --manifest-path tests/Cargo.toml
cmake -S tests -B /tmp/stream-tests -DCMAKE_BUILD_TYPE=Release
cmake --build /tmp/stream-tests --target stream-replay
ctest --test-dir /tmp/stream-tests -R '^stream-replay$' -V
cargo test --frozen --manifest-path tests/replay/Cargo.toml
```

The Quality workflow runs both suites. CTest invokes the Rust runner and the freshly built C++ checks. A failed assertion, missing fixture or nonzero child exit fails the run. The Rust tests include malformed pairs and sensitivity controls.

To replay an extracted 15-second 1440p120 pair privately, run

```sh
cargo run --frozen --manifest-path tests/replay/Cargo.toml -- pair /tmp/stream-tests/stream-replay /path/to/host.json /path/to/laptop.json
```

Use a trusted local executable. Use `import HOST LAPTOP` in place of `pair EXE HOST LAPTOP` to print a reduced JSON fixture for review. Keep raw reports outside Git.

For a stage breakdown without running the native replay, use a matched 15-second 1440p120 pair at 60 or 120 Mbps, or a 1440p60 control pair at 8, 120 or 240 Mbps:

```sh
cargo run --frozen --manifest-path tests/replay/Cargo.toml -- stages /path/to/host.json /path/to/laptop.json
```

Each known stage has an observed count and last tick in local receipt order. Timed stages also show the maximum duration and its tick. Ties use the earliest tick. A zero count and null maximum mean no event was observed. A measured duration can be zero. Host capture polls are also counted separately as new acquisitions and refreshes.

The output identifies the frame rate and bitrate target separately. The 60 fps default target is 8 Mbps, so it differs from both 120 fps targets. The peak outstanding count samples the number of pictures outstanding immediately after a host send completes. Its tick identifies that send. A null peak means no send was observed. The 60 fps path exchanges one picture at a time. The 120 fps path allows two. The oldest pending age at send completion is reported separately as a timed stage. The summary also counts sent pictures without observed acknowledgements and received pictures without observed paint. Neither difference establishes a drop.

The outcome distinguishes cancellation before video and the supported interrupted mismatch from completion. Values are observations even on interrupted runs. Helper records can arrive out of execution order or stop before the stream. Readback and encoder timings include the operations described in [SHARE.md](../../crates/session/SHARE.md#installed-desktop-history), and timings may overlap. Do not add them, compare clocks between devices, infer physical presentation, or assign a cause from a maximum.

The stage breakdown uses the same outcome and history eligibility rules as import, with the additional 60 fps profiles above. Import and native replay remain 120 fps only. It supports complete pairs, the recorded mismatch/EOF combination and cancellations before video. A completed report with a withheld or otherwise unpainted picture is excluded. Reports must have matching run keys, roles, profile, intact retained history and consistent stage ticks. The stage breakdown also rejects unknown or wrong-role event codes. A rejected report means inspect the originals. Never fill gaps by matching wall times.

For incomplete evidence, run the separate read-only diagnostic command.

```sh
cargo run --frozen --manifest-path tests/replay/Cargo.toml -- inspect /path/to/host.json /path/to/laptop.json
cargo run --frozen --manifest-path tests/replay/Cargo.toml -- inspect /path/to/host.json -
```

Use `-` for exactly one missing peer. Supplied reports must have the correct roles, a supported paired profile and matching run keys. Inspection accepts other interruptions, unpainted pictures and truncated histories. It validates event values, ordered picture ticks, prerequisites and transport state. Missing transport prerequisites are allowed only before a declared evicted prefix. Native helper records can be omitted independently, so their absence is unknown. Inspection does not change `stages`, `import` or `pair` eligibility.

Each side reports a bounded outcome, with unsupported interruptions grouped as `other_interruption`, along with the observed total, retained count, history completeness, per-stage retained counts and last observed stage in local receipt order. The laptop also counts retained receives without a retained paint. This does not establish a drop, particularly with truncated history. A missing side is null, truncated counts exclude evicted rows and a null last stage means no retained event was observed.

The common tick is the latest scheduled tick explicitly present in both host sends and laptop receives. Null means none is known. These observations do not prove causes, elapsed time or physical presentation. Native helper records can be omitted before observation, including when a history is intact. Output excludes report strings, identifiers and connection details. Keep originals private and never compare device clocks.

## Reference pair and recorded evidence

| Role | CPU and RAM | GPU and driver | Independent check |
| --- | --- | --- | --- |
| Host | Ryzen 9 7900X, 64 GB | RTX 4080, 32.0.16.1088 | Hardware H.264 encoder and output checks |
| Laptop | Core Ultra X7 358H, 32 GB | Intel Arc B390, 32.0.101.8860 | NV12 staging copy and map waits |

These are owner-reported reference configurations on a 2 Gbps LAN. The GPU probes check the selected adapter name and reject software adapters. Record actual driver, power state and build separately. Model costs come from the reports. The simulator does not infer a GPU's performance from its name.

The five reduced rc.4 fixtures preserve accepted input schedules, stage counts and numeric timing summaries. Each character represents one scheduled tick at 120 Hz. N denotes a new acquisition, R a repeated texture and a dot means no accepted input recorded. After an interruption the remaining dots are unobserved, not drops. The marker definitions are in [SHARE.md](../../crates/session/SHARE.md#optional-paired-collection).

| Trial | Mbps | Input → output | Sent → received → painted | Full-window wait |
| --- | ---: | --- | --- | ---: |
| complete A | 60 | 961 → 961 | 961 → 961 → 961 | 13.430 s |
| complete B | 60 | 934 → 934 | 934 → 934 → 934 | 13.668 s |
| mismatch | 60 | 191 → 190 | 185 → 185 → 175 | 2.659 s |
| mismatch | 120 | 213 → 212 | 191 → 191 → 181 | 2.667 s |
| cancelled | 120 | 0 → 0 | 0 → 0 → 0 | 0 |

Both mismatches ended with host send tick 344 and ACK 343. Accepted input continued to ticks 350 and 366 respectively. Each host reported exit 4. A missing output marker alone cannot prove which guard fired. The two failed runs have no completed FPS result. Separate picture delivery from packet retransmission and physical display refresh.

### What the portable run proves

1. **Recorded schedule, synthetic bitstream.** Both bitrate selections pass the real scheduling, framing, H.264 prefix and drain checks with valid synthetic prefixes. The clean control ends the partial schedule normally. It does not recreate the original bitstream. Repeated images changing to fresh ones trigger synthetic keyframes. A separate generated workload alternates still scenes, motion, abrupt cuts and high detail.
2. **Injected failures.** At the final recorded input of each mismatch case, separate trials reject an IDR without repeated parameter sets, an incorrect timestamp and an over-limit picture. They exercise the picture parser, FIFO matching and framing boundary respectively. These are three possible causes of a similar symptom. No Media Foundation exit or driver is simulated. Inspect the next native stage before changing validation.
3. **Simulated bottleneck.** Each scenario offers 15 seconds of continuous work. Use the median encode time and median per-painted-tick sum of decoder output, readback, BGRA conversion and paint durations. One serial viewer, two outstanding pictures, 16 decoder slots, an assumed 6 ms RTT and no bandwidth cap form the baseline. ACK follows admission. The model omits OS pipe buffering, GPU overlap, byte sizes, startup and hardware scheduling. Sender wait is model-specific. Never equate it with measured network RTT. The simulated FPS for a failed trace is a hypothetical full run.
4. **Sensitivity.** Change one assumption at a time. Compare an eight-picture window, zero RTT, a 40 ms RTT, a 50 ms ordered stall every 120 pictures and subtracting the median readback cost. The last case is optimistic. It estimates headroom and cannot predict D3D11 presentation cost.

## One Windows machine at a time

Build from an x64 MSVC 14.44 developer shell with the Windows 10.0.26100 SDK and Ninja. The Windows stream lab workflow also builds an unsigned test artifact on matching PRs and by manual dispatch. Verify the SHA-256 against the job log and follow device policy before running. These probes are outside the installer and never use enrollment, screen capture, network traffic or video files.

```bat
cmake -S tests/replay/windows -B build -G Ninja -DCMAKE_BUILD_TYPE=Release
cmake --build build
```

Run only the approved local role. Replace 0 with its DXGI adapter index if needed. Redirect both output streams to a private log. Close competing workloads first.

- Gaming PC — `build\stream-lab.exe host 0 > host-lab.txt 2>&1`. Two 15-second runs use the production asynchronous hardware transform, 60 then 120 Mbps, with prebuilt synthetic NV12 textures. No receiver can block it. A failure stops the sequence and records the native stage. Check target rate, last input and output ticks, sample sizes, frame ordering, drain and hardware attribution. A successful drain alone does not establish 120 fps.
- Laptop — `build\stream-lab.exe laptop 0 > laptop-lab.txt 2>&1`. After warm-up, alternate 480 paired D3D11 staging readbacks with Sleep(1) and Sleep(0) on identical synthetic textures. Compare median map time, p95 total time and over-budget counts. Sleep(0) can consume CPU. This is a bounded diagnostic comparison, not a production polling recommendation. No decoder or display is exercised.

If both probes pass but live playback fails, examine actual decoder surface ownership, message pumping, pipe backpressure and capture changes on the paired run. Review the [system map](../../docs/architecture.md) before changing any shared contract.
