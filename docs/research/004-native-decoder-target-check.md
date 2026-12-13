# Native decoder target check

**Status: awaiting a run on the intended Windows laptop.** This is a
headless 1080p60 decode experiment. No host PC, capture, or LAN connection is
required. Do not start it on a device without the owner's approval.

## 1. Prepare and verify the input

Use one reviewed source revision throughout; record `git rev-parse HEAD`.
Follow the [offline generator recipe](../../prototypes/windows-video/fixture-gen/README.md#build-generate-and-verify)
from the repository root, including the verifier. That checks all 60
synthetic pictures with a software decoder. The known pair was reproduced
with FFmpeg/FFprobe 7.1.5; other builds can produce different bytes even
when verification passes. Set `fixture` to the verified output directory
(e.g. `fixture="$build/first"` after the generator recipe). Check the same
pins on the laptop, immediately before feeding the decoder:

```bash
(
  set -e
  cd "${fixture:?set fixture to the verified output directory}"
  sha256sum --check --strict <<'EOF'
d3438b28895849976e046f82c4798d1d40931562b10a3bc22637061299d40419  synthetic-60.csv
b554078b735527a66890672ec2c45586e2554646051d1698ccd8945099d7864a  synthetic-60.h264
EOF
)
```

Stop on any mismatch. Do not repin the binary or substitute the older
six-picture fixture. Transfer only the synthetic pair by an approved
mechanism, if needed; do not check it in.

## 2. Run on the approved laptop

Build the x64 decoder from the reviewed revision. The
[shared Windows build entry point](../../prototypes/windows-video/decode/README.md#pinned-windows-builds)
also builds the kit helpers. Use Rust 1.100.1. In Command Prompt, the desktop
C++ tools (MSVC 14.44) and Windows SDK 10.0.26100.0 must already be
installed. Call your Visual Studio installation's
`VC\Auxiliary\Build\vcvarsall.bat` with
`x64 10.0.26100.0 -vcvars_ver=14.44`. Stop if it fails. Then, from the
repository root, build into a **new** output directory:

```bat
set "STREAM_IO_SYNTHETIC_KIT="
cargo +1.100.1 run --locked --manifest-path prototypes/windows-video/decode/Cargo.toml --bin stream-io-decoder-build -- "%TEMP%\stream-io decoder"
```

A successful build produces `video-decode.exe` and `headers.txt` in
that directory. Alternatively use the
[MinGW build recipe](../../prototypes/windows-video/decode/README.md#build-and-run).
Record the compiler, SDK or MinGW version, and binary SHA-256. Use the
[local profile guards](../../prototypes/windows-video/decode/README.md#local-profile-guards)
to check malformed-input rejection separately from the native decode run.

### Native Windows without WSL

Open PowerShell with Rust 1.100.1 installed. Set `$decoder`
to the absolute reviewed executable path and `$fixture` to the verified
1080p60 fixture directory on the approved laptop. From the repository
root, start with the actual adapter list and select an index from it:

```powershell
$target = Join-Path $env:TEMP 'stream-io decoder tools'
cargo +1.100.1 build --locked --manifest-path prototypes/windows-video/decode/Cargo.toml --target-dir $target --bin stream-io-decoder-target
if ($LASTEXITCODE -ne 0) { throw 'Decoder runner build failed.' }
$runner = Join-Path $target 'debug/stream-io-decoder-target.exe'
Get-FileHash -LiteralPath $decoder -Algorithm SHA256
& $runner --decoder $decoder --list-adapters
if ($LASTEXITCODE -ne 0) { throw 'Adapter listing failed; stop.' }
$adapter = Read-Host 'Enter the listed index of the intended adapter'
& $runner --decoder $decoder --adapter-index $adapter --fixture-dir $fixture
"decoder runner exit=$LASTEXITCODE"
```

If the intended adapter cannot be identified, stop before entering an
index. The runner rechecks both exact pins and sizes, runs `--probe`
first, then uses a binary temporary file as inherited stdin for
`--pre-eos60`. It sends CSV bytes followed by H.264 bytes through EOF,
without a PowerShell text pipeline. Each direct child has a 15-second
wait; exit 124 means a timeout and the direct child was stopped and
reaped. This is not a process-tree timeout or a timing result. Preserve
the console transcript locally. The Rust unit tests exercise the helper
with harmless child processes.

### WSL alternative

In local WSL Bash with Windows interop, set `decoder` to the absolute path
to the built executable. Run `timeout -k 5s 15s "$decoder" --list-adapters`.
Select the intended hardware adapter from **that** list and set
`adapter_index` to its index. If the adapter cannot be identified, stop.
Run the probe before replay. Set `fixture` to the verified directory from
step 1. Keep the resulting transcript local. WSL's timeout bounds the
caller's wait, not Windows process cleanup. If it expires, stop and check
that the launched Windows decoder process is no longer running before
repeating any step.

```bash
(
  set -e -o pipefail
  timeout -k 5s 15s "${decoder:?set path to video-decode.exe}" \
    --probe "${adapter_index:?select a verified adapter index}"
  cat -- "$fixture/synthetic-60.csv" "$fixture/synthetic-60.h264" |
    timeout -k 5s 15s "$decoder" --pre-eos60 "$adapter_index"
)
```

## 3. Record the verdict

| Verdict | Evidence required |
| --- | --- |
| Native pre-EOS decode passes | Exit 0; `first_verified_pre_eos` occurs before `begin_eos_drain` and reports the verified frame ID, matching expected PTS and number of submitted inputs; then `stream=drained submitted=60 output=60` and `status=decoded_pre_eos frames=60`. The decoder checks unique expected PTS and selected-device NV12 surfaces. |
| Drain-only output | `stage=no-verified-output-before-eos` is a failure of the early-output gate, even if all 60 pictures eventually match. |
| Blocked or failed | Missing approved target, hash failure, unsupported probe, timeout, other nonzero exit, or missing/misordered markers. Identify the first failing step; do not silently change adapters or retry with weaker validation. |

Record Windows build and architecture, GPU and driver, adapter index and
LUID, exact commands and exit codes, revision, tool versions, binary and
fixture hashes, and ordered probe/replay output. A successful run only
means a verified native output before Media Foundation EOS/drain: the
decoder has already consumed and authenticated all input through stdin
EOF. If the first marker reports `after_inputs=60`, no output before the
last submission was observed. This is not a timing or latency result.

**1440p60 stays a separate experiment.** The current executable is pinned
to the tested fixture bytes and 1920×1088 coded / 1920×1080 visible
geometry; do not feed a 1440p stream to it. Software loopback does not
establish native compatibility above 1920×1088. Microsoft's
[H.264 decoder format constraints](https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-decoder#format-constraints)
make DXVA above that resolution dependent on the selected GPU. Design a
separate reviewed fixture and probe at the desired coded geometry after
the 1080p baseline. Dedicated decode-engine attribution and display
presentation require the [separate native evidence procedure](001-windows-video-feasibility.md#native-experiment);
LAN readiness is tracked by the [O001 acceptance gates](../spec/001-playable-lan.md#acceptance).
