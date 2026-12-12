# Stream I/O

[![Open the Stream I/O concept trailer — Leave the desk. Keep the game.](docs/media/stream-io-wide.png)](docs/media/stream-io-wide.mp4?raw=true)

**[Watch the concept trailer (22 seconds, MP4)](docs/media/stream-io-wide.mp4?raw=true)** · [Run the offline demo](prototypes/laptop-client-ui/README.md#run-and-test-locally)

We’re building Stream I/O so you can leave a game running on your Windows PC
and keep playing on a Windows laptop over your home network. Today’s demo
simulates the connection. Live game streaming is still in development.

## What you can run today

| Area | Evidence on `main` | What it does not establish |
| --- | --- | --- |
| [Optional browser accounts](prototypes/account-service/README.md) | Run a self-hosted web profile with email verification, password reset and two-factor sign-in. Use Stalwart SMTP for mail or a disposable local mailbox for tests. | Live mail delivery, Windows app integration or permission to access a gaming PC. |
| [Portable checks](tools/check-portable.sh) | C++ pattern and scheduler, conversion model, fixture validation and writing, frame accounting, and Python latency-scoring tests. | Windows APIs, GPU behavior, or live replay. |
| [Offline video fixture](prototypes/windows-video/fixture-gen/README.md) | Generate and software-decode a synthetic 60-picture H.264 stream with a checked frame index and hashes. | Native decode before EOS, rendering, or network delivery. |
| [Windows preflight](prototypes/windows-api-probe/README.md) and [DXGI metadata probe](prototypes/windows-dxgi-capture/README.md) | Hosted x64 MSVC builds, with safe rejection tests for the metadata probe. | Successful acquisition on the intended PC or laptop. |
| [Windows encode reference](prototypes/windows-video/encode/README.md) and [decode reference](prototypes/windows-video/decode/README.md) | Hosted MSVC builds and documented local experiments using synthetic input. | A verified end-to-end video path on the intended devices. |
| [Private laptop preview](prototypes/laptop-client-ui/README.md#private-normal-app-fixed-preview-build) | The normal Windows app entry point has an explicit private build feature for a fixed native test clip. [Hosted Windows CI](https://github.com/lhajoosten/stream-io/actions/runs/47271486470/job/144834884969) observed native Play, Stop, complete restart and normal close while active. | Default-feature availability, WebView preview status, real LAN or GPU validation, or a distributed binary. |

CI runs on GitHub-hosted `windows-2022` and `ubuntu-24.04` runners.
To run the portable suite locally, use Bash, a C++17 compiler, and Python 3
from the repository root.

```bash
bash tools/check-portable.sh
```

The [fixture recipe](prototypes/windows-video/fixture-gen/README.md) also uses
FFmpeg, FFprobe, and libx264. It generates test media locally; no generated
media is needed for the portable suite. Native Windows build and run steps
are in the individual prototype guides. Use only a dedicated clean test
output on an approved device for a capture experiment. For a headless
laptop test, start with the [native decoder target check](docs/research/004-native-decoder-target-check.md).

## First playable milestone

The [O001 spec](docs/spec/001-playable-lan.md) defines acceptance: 1080p60
video with observed hardware encode and decode, a capture-to-presentation
p95 target of 50 ms, game audio, authorized keyboard and mouse control, an
authenticated and encrypted paired session, and a continuous 60-minute
run. These gates must be demonstrated on the intended Windows PC and laptop;
a successful hosted build or a software fixture run does not satisfy them.
Use the [manual physical-test handoff](docs/operations/physical-test-handoff.md) to separate the requested
owner action, separately approved scope, and sanitized evidence. A task or
issue state is not hardware evidence.

A separate 1440p60 software loopback passed, but 1080p60 remains the first
target-hardware milestone. For [Microsoft’s H.264 decoder](https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-decoder#format-constraints),
DXVA above 1920×1088 depends on underlying hardware support. Verify the
selected laptop GPU and driver before claiming 1440p hardware decode.

Read the [Windows feasibility plan](docs/research/001-windows-video-feasibility.md)
for the first synthetic video path and the
[measurement protocol](docs/measurement/001-capture-to-presentation.md)
for frame identity and latency evidence. The
[architecture decision](docs/adr/0001-rust-engine-cpp-reference.md) records
Rust as the preferred production engine language and C++ as an independent
reference. An API or codec in a C++ probe is not a production commitment.

## Contributing

Start with [CONTRIBUTING.md](CONTRIBUTING.md), the [repository constitution](AGENTS.md)
and [OWNERS.md](OWNERS.md).

## License

The [MIT License](LICENSE.md) covers Stream I/O’s original code and
documentation. Include the copyright and permission notices in all copies
or substantial portions of this work.

- Third-party dependencies and other third-party material retain their own
  terms. The project grant excludes [bundled third-party license texts](tools/windows-packages/licenses/)
  and third-party notices generated for web builds and Windows packages.
- The grant excludes the [concept trailer](docs/media/stream-io-wide.mp4),
  its [poster](docs/media/stream-io-wide.png) and Stream I/O brand assets,
  including the logos, wordmark and [app icon](prototypes/laptop-client-ui/src-tauri/icons/icon.ico).
  It grants no trademark rights.

For an earlier release, consult the license at that revision.
