# Historical Windows package inventory

This inventory supports [issue #348](https://github.com/lhajoosten/stream-io/issues/348). It identifies candidates for a controlled playback comparison. A known-good build, regression boundary and hardware compatibility remain unestablished. No installer was executed for this inventory. Windows experiments require separate approval and the same release's host and laptop packages.

## Published packages

On 2026-12-19, all four releases listed the two unsigned Windows x64 installers, `SHA256SUMS.txt`, and `INVENTORY.txt`. All required installers and manifests were present. The table gives the installer SHA-256 values. The linked release pages contain the corresponding manifests and per-file payload hashes. The inventory's source and tag matched the release metadata and the Git tag's commit for each row.

| Release | Tagged source commit | Desktop installer SHA-256 | Laptop installer SHA-256 |
| --- | --- | --- | --- |
| [v0.4.0-rc.9](https://github.com/lhajoosten/stream-io/releases/tag/v0.4.0-rc.9) | `c30f1259172ba1c668f71ceee8a03a336b6e9008` | `6bac0992a22f4eae702c8eaec66c478e640555229cf8844f9ab864c3c447d9e7` | `9b1f5a662892258bf45f1692df375a6d4d5d6af1a7fd6d1f7de836dba15558c9` |
| [v0.4.1](https://github.com/lhajoosten/stream-io/releases/tag/v0.4.1) | `3ddc7bf1f9213d391164a32351e11b0540acacca` | `a52e950c7b8ead37965d405391d5c2694e1685faef9ab9a2306b974eb959d014` | `626e416da8c0b8b24b768b508b5ac8640784f76dc5d82187f32f3351bc3b815c` |
| [v0.4.2](https://github.com/lhajoosten/stream-io/releases/tag/v0.4.2) | `97fd55e48de03080c907f8d6545e4c427a5494cf` | `0b4096b34e4cc7b9bddefddaf009c2122dcac9caeed05fde9561a90f7482f645` | `dac1cc9677cb3ac0b9becb433c9b5a9d374342b70dde0003450fd9725b8304e3` |
| [v0.4.3](https://github.com/lhajoosten/stream-io/releases/tag/v0.4.3) | `4bd4f51e814cd70b628d11a790abe1fa5482d2b3` | `576069ace7f35f8c3ccc38f3957613957e7b1f6c55b971b283377770099caaa8` | `f2e1335298d8d7cf378025ecc925a1a014cd4935bb152b3707e18f1ee61642ce` |

The host file is `Stream-IO-Desktop.exe`. The laptop file is `Stream-IO-Laptop.exe`. Each published inventory labels its target `x86_64-pc-windows-msvc` and calls it an unsigned hardware preview. Each lists both `video-share-1440-120.exe` and `video-decode-1440-120.exe`, as well as their 1440p60 counterparts. Independent extraction and installed payload verification remain outstanding.

## Settings and comparability

The tagged guides for [rc.9](https://github.com/lhajoosten/stream-io/blob/c30f1259172ba1c668f71ceee8a03a336b6e9008/docs/release/hardware-test-guide.md), [0.4.1](https://github.com/lhajoosten/stream-io/blob/3ddc7bf1f9213d391164a32351e11b0540acacca/docs/release/hardware-test-guide.md), [0.4.2](https://github.com/lhajoosten/stream-io/blob/97fd55e48de03080c907f8d6545e4c427a5494cf/docs/release/hardware-test-guide.md), and [0.4.3](https://github.com/lhajoosten/stream-io/blob/4bd4f51e814cd70b628d11a790abe1fa5482d2b3/docs/release/hardware-test-guide.md) describe the same view-only profiles for these comparisons.

| Comparison | Selection on both devices | Host / laptop helper | Codec requirement |
| --- | --- | --- | --- |
| 1440p120, 60 Mbps | 2560 × 1440 at 120 fps, **Profile default** | `video-share-1440-120.exe` / `video-decode-1440-120.exe` | H.264 Main Level 5.2 |
| 1440p120, 120 Mbps | Same resolution and frame rate, **120 Mbps** | Same 120 fps helpers | H.264 Main Level 5.2 |
| 1440p60 control | 1440p experimental, 60 fps, **Profile default** | `video-share-1440.exe` / `video-decode-1440.exe` | H.264 Main Level 5.1 |

The 60 fps default is **8 Mbps**. The documented overrides are 120 and 240 Mbps. Thus a 1440p60 default control differs in bitrate as well as frame rate. A 60 Mbps selection at 1440p60 is unavailable in these documented profiles. The values are encoder targets. Payload rates remain unmeasured. Match resolution, frame rate, bitrate and duration at both ends. A 2560 × 1440 eligible source display is required. Codec support and actual behavior remain device-dependent. A picture over 1 MiB stops the attempt and there is no automatic fallback.

The tagged packaging sources describe optimized MSVC host helpers (`/O2 /MT`), with `STREAM_IO_DESKTOP_1440=1` for the 60 fps variant and `STREAM_IO_DESKTOP_120=1440` for the 120 fps variant. Rust helper builds use `--frozen --release` for the Windows MSVC target. See the [rc.9 packaging source](https://github.com/lhajoosten/stream-io/blob/c30f1259172ba1c668f71ceee8a03a336b6e9008/tools/windows-hardware/build.py), [0.4.1 packaging source](https://github.com/lhajoosten/stream-io/blob/3ddc7bf1f9213d391164a32351e11b0540acacca/tools/windows-hardware/build.py), [0.4.2 packaging source](https://github.com/lhajoosten/stream-io/blob/97fd55e48de03080c907f8d6545e4c427a5494cf/tools/windows-hardware/build.py), and [0.4.3 packaging source](https://github.com/lhajoosten/stream-io/blob/4bd4f51e814cd70b628d11a790abe1fa5482d2b3/tools/windows-hardware/src/build.rs). These are source-defined build settings. The exact compiler version, packaging-tools revision used for each published build, effective runtime encoder settings and installed state remain unverified.

## Verification and remaining work

#### Locally verified

On Linux x86_64 under WSL2 at `4d6a49f257cb2bc835d19cd0d1eb30804e1df9fe`, we read the release metadata through the GitHub API and downloaded each release’s four assets using `gh release download`. For each release, `sha256sum -c SHA256SUMS.txt` passed for both installers. The computed installer digests and computed manifest digests matched GitHub's release asset digests. The release-provided manifests and GitHub digests share a publication origin. Source-to-binary reproducibility and authenticity remain independently unproven. Recheck hashes and the published inventory before any separately approved installation.

No Windows hardware run, clean-install/upgrade comparison, playback measurement, or installed payload verification was performed. For the remaining experiment, hold the wired devices, drivers, power, displays, network and moving scene constant. Distinguish upgrades from clean installs. Record actual payload rate, source skips, unique display cadence, gaps, startup and stalls where available, and mark unavailable metrics. GDI paints do not establish display feedback. Report inconclusive results when the first divergence cannot be reproduced.
