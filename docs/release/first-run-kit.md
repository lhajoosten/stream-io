# Private Windows first-run kits

This local maintainer build prepares two unsigned folders for an owner-operated
[first run](../../crates/session/FIRST-RUN.md).
The guided test sends generated motion only. The command never starts a built
program, installs a runtime, uploads files or changes the
[connection preview](windows-packaging.md). Building grants no device access
or distribution approval.

## Build on the maintainer’s Windows x64 machine

Use a dedicated ordinary account on a trusted builder. Start in a clean
checkout of the reviewed commit. Keep personal names out of build and cache
paths because binaries can embed them. Use a short, owner-only, non-synced
path on a fixed local drive for the build and output. Avoid links and
junctions. The parent of the new destination must already exist outside
the checkout.

Provision Git, Visual Studio 2022 with MSVC 14.44 x64 and SDK
10.0.26100.0, Rust 1.100.1 for `x86_64-pc-windows-msvc`, and the
[pinned Node and pnpm versions](../../apps/laptop/package.json).
Use a clean developer environment with trusted tools, Cargo configuration
and dependency caches. Staging works offline. If the caches need population,
use approved registries in a **disposable** checkout of the same commit first.
Run `cargo fetch --locked --target x86_64-pc-windows-msvc` in both
`crates/session` and
`apps/laptop/src-tauri`. Fetch the staging tool’s locked dependencies with
`cargo +1.100.1-x86_64-pc-windows-msvc fetch --locked --target x86_64-pc-windows-msvc --manifest-path tools/first-run-kit/Cargo.toml`. Run
`pnpm install --frozen-lockfile --ignore-scripts` in `apps/laptop`.
For historical source revisions carrying `package-lock.json`, use their pinned
Node and npm versions and run `npm ci --ignore-scripts --no-audit --no-fund`
in the archived laptop app’s directory before starting the offline build.

From the repository root in Command Prompt, stop on any error. Check the
commit against the approved revision before proceeding. Replace the example
destination with a fresh folder name for every attempt.

```bat
git rev-parse HEAD
node .github\actions\msvc\setup.ts cargo.exe +1.100.1-x86_64-pc-windows-msvc run --frozen --manifest-path tools\first-run-kit\Cargo.toml -- C:\Private\trial01
```

The [builder](../../tools/first-run-kit/src/stage.rs) extracts tracked source at
that commit into temporary storage. It builds the native and setup pages,
uses frozen Cargo builds with explicit binaries and features, and builds the
synthetic encoder and decoder with the pinned MSVC toolchain. The
[shared decoder builder](../../prototypes/windows-video/decode/README.md#pinned-windows-builds)
compiles the decoder sources from the selected commit’s archive.
The builder embeds the setup window, encoder and decoder SHA-256 values
in First Run so motion checks need no hash entry.
It requests `STREAM_IO_SYNTHETIC_KIT=1` to omit display modes from decoders
that support them. It clears all [hardware installer](windows-hardware.md)
home window pins before compilation and verifies the decoder contains
only synthetic live modes. This kit keeps its local motion approval prompt
and has no desktop actions. There is no loopback build, desktop capture program,
audio or input session, offline demo, profile, key or certificate in either kit.

## Review before any use

Each folder contains **only** the named executables. Both include
`stream-io-first-run.exe` and `stream-io-setup-window.exe`.

| Folder | Other files |
| --- | --- |
| `host` on the gaming PC | `stream-io-pair.exe`, `stream-io-host.exe`, `video-encode.exe` |
| `laptop` on the laptop | `stream-io-laptop-shell.exe`, `video-decode.exe` |

Keep the sibling `INVENTORY.txt` on the builder. It records the source commit,
target and SHA-256 of every executable. The build prints its digest separately.
Require an independent review of the source, dependencies, toolchain,
[license and notice obligations](windows-packaging.md#public-uploads-require-separate-authorization),
inventory and final bytes. A checksum alone cannot authenticate a publisher.
For example, a reviewer can run these checks in PowerShell in the output folder.

```powershell
Get-Content .\INVENTORY.txt
Get-FileHash .\INVENTORY.txt -Algorithm SHA256
Get-ChildItem -Force -Recurse
Get-ChildItem host,laptop -File -Force | Get-FileHash -Algorithm SHA256
Get-ChildItem host,laptop -File -Force | Get-AuthenticodeSignature | Select-Object Path,Status
```

Only with separate approval for private use, supply each device its own
verified folder and provide the reviewed hashes over an independent trusted
channel. Recheck the exact inventory and hashes after transfer, including
First run itself. Expect `NotSigned`. Stop on any discrepancy, unexpected
file, policy block or warning. Never use a file supplied alongside a program
as its own approval. Discard incomplete outputs from consideration.

## Owner handoff

Follow the [physical handoff](../operations/physical-test-handoff.md) for
each device and operation. Require a private LAN, approved adapter indices,
owner-only NTFS storage, supported graphics and Media Foundation components,
and Evergreen WebView2 on both devices. Follow [First Run](../../crates/session/FIRST-RUN.md)
for the temporary network scope and how to cancel.

Open `stream-io-first-run.exe` in the verified folder on each machine.
The launcher checks the setup window and local codec against the embedded
hashes, then opens Stream I/O. Stop if the displayed role is wrong.
For these kits, the pairing and motion program is `stream-io-setup-window.exe`.

1. On the gaming PC, choose **Pair devices → Show code**.
2. On the laptop, choose **Pair devices → Enter code**, type the six digits
   and choose **Find PC**.
3. Check both addresses and compare the separate eight digits side by side.
   Approve on both screens only if everything matches. Check **Paired here** on both.

Code pairing needs no developer shell, OpenSSL, hash entry or manual transfer.
Both owners can optionally choose **Bluetooth** to discover the PC
instead of using LAN announcements. Nearby devices may then see the
gaming PC’s private IP address. Both methods need the same private LAN.

Paired devices open directly to the test presets. Check **Adapter** on
each PC and select the approved local index. Both owners must explicitly approve the same
[generated test](../../crates/session/LIVE-TEST.md#optional-setup-window).
Check visible motion, both results and cleanup. Removing a kit does not
revoke pairing.

## Verify the build procedure

For offline tests with disposable Git commits, synthetic headers and mocked Windows tools, run
`cargo test --frozen --manifest-path tools/first-run-kit/Cargo.toml` from the
repository root with Rust 1.100.1. Use the staging procedure above to build and verify
the executable inventory on Windows.
