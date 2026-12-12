# Stream I/O

We’re building Stream I/O, a self-hosted game streaming platform for
Windows. The goal is to leave a game running on your gaming PC and keep
playing on your laptop over your home network.

[![Leave the desk. Keep the game. Open the Stream I/O concept trailer.](docs/media/stream-io-wide.png)](docs/media/stream-io-wide.mp4?raw=true)

**[Watch the concept trailer (22 seconds, MP4)](docs/media/stream-io-wide.mp4?raw=true)** · [Try Windows desktop sharing](#try-windows-desktop-sharing) · [Explore the Windows prototypes](#windows-prototypes)

**Live gameplay is still in development.** The Windows hardware test kit
supports paired, view-only desktop sharing on a private LAN. Audio, remote
input, sustained frame rate and physical latency remain part of the
[playable LAN milestone](#first-playable-milestone).

## Try Windows desktop sharing

Use two approved Windows x64 devices on the same private LAN. Follow the
[hardware test guide](docs/release/hardware-test-guide.md) to verify and
install the same reviewed build as **Host** on the gaming PC and **Laptop**
on the viewer.

1. Open Stream I/O on both devices. Start on the gaming PC and follow
   [First Run](crates/session/FIRST-RUN.md) to pair with a six-digit code.
   Compare the separate safety number on both screens before approving.
2. Follow the [desktop sharing procedure](docs/release/hardware-test-guide.md#share-your-desktop-from-the-app).
   Select the exact display on the gaming PC. Match resolution, frame rate
   and bitrate on both devices, and use the 15-second session for the first attempt.
3. Choose **Share desktop** on the PC and **Watch desktop** on the laptop.
   Approve the prompts on each device. To cancel, use **Stop** and verify
   on both screens that the session ended.

## Windows prototypes

Before using real devices, follow the [physical test procedure](docs/operations/physical-test-handoff.md).
The owner approves the machines and each test separately. Pairing alone
doesn’t authorize a video test.

| What to try | How it works |
| --- | --- |
| [Windows host](crates/session/README.md) and [laptop connection](crates/session/WINDOWS-LAB.md#approve-connect-and-stop) | The host starts idle. **Wait for laptop** opens a 60-second window for one attempt. Both devices verify each other using TLS 1.3. |
| [Synthetic test scene](prototypes/lan-video-contract/setup-test/README.md) | A separate test sends 600 pre-encoded H.264 frames of color bars and a changing counter over the LAN. This test never captures the desktop. |
| [Native player](prototypes/windows-video/decode/README.md#received-setup-test-for-190) | The laptop decodes the received frames with Media Foundation. The optional windowed player supports resizing and fullscreen. |

If your Windows build includes **First Run**, [pair with a six-digit code](crates/session/FIRST-RUN.md).
Start on the gaming PC and keep both screens in view.
For the standalone connection test, follow the
[Windows lab guide](crates/session/WINDOWS-LAB.md#windows-builds).
The [Windows packaging guide](docs/release/windows-packaging.md) covers
unsigned x64 preview ZIPs for the connection test. The test scene and
player require separate builds.

## How it fits together

[Rust](docs/adr/0001-rust-engine-cpp-reference.md) runs the host and
session logic and [starts the synthetic setup test](prototypes/lan-video-contract/setup-test/README.md#one-attempt).
The [reference video player](prototypes/windows-video/decode/README.md)
uses C++. The [laptop app](apps/laptop/) uses Tauri for the Windows
connection and React with TypeScript for the setup controls. Developers
use Python to [analyze latency](tools/latency-score/README.md).

The [optional account service](prototypes/account-service/README.md)
provides browser profiles. Device pairing and sharing approval happen in
the Windows app.

## First playable milestone

The [playable LAN spec](docs/spec/001-playable-lan.md#acceptance) sets
these targets for the intended Windows PC and laptop. They still need
independent verification on that hardware.

- Stream 1080p at 60 fps with hardware encoding and decoding. Measure frame
  delivery, drops and stalls.
- Keep [capture-to-presentation latency](docs/measurement/001-capture-to-presentation.md)
  at or below 50 ms at the 95th percentile.
- Carry game audio and authorized keyboard and mouse input in the same
  authenticated, encrypted session. Reject unpaired or revoked devices and
  release held inputs on disconnect.
- Sustain [60 minutes of continuous play](docs/measurement/002-endurance.md)
  without reconnecting or restarting.

## Contributing

Start with [CONTRIBUTING.md](CONTRIBUTING.md), the [repository constitution](AGENTS.md)
and [ownership guide](OWNERS.md). Run the portable video and measurement
checks from the repository root with Bash, a C++17 compiler, Rust 1.100.1 and
Python 3.

```sh
bash tools/check-portable.sh
```

## License

The [MIT License](LICENSE.md) covers Stream I/O’s original code and
documentation. Include the copyright and permission notices in all copies
or substantial portions of this work.

- Third-party dependencies and other third-party material retain their own
  terms. The project grant excludes [bundled third-party license texts](tools/windows-packages/licenses/)
  and third-party notices generated for web builds and Windows packages.
- The grant excludes the [concept trailer](docs/media/stream-io-wide.mp4),
  its [poster](docs/media/stream-io-wide.png) and Stream I/O brand assets,
  including the logos, wordmark and [app icon](apps/laptop/src-tauri/icons/icon.ico).
  It grants no trademark rights.

For an earlier release, consult the license at that revision.
