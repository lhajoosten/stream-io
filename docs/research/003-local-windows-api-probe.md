# Local Windows API probe results

On 2026-12-01, the C++ feasibility probe built twice with MinGW under WSL2 and produced byte-identical Windows executables. The executable enumerated DXGI adapters and outputs and passed explicit D3D11 video-device and COM/Media Foundation initialization checks on the local Windows instance reached through WSL2. T021-A01 independently verified the build and enumeration. T025-A01 independently verified the runtime sequence using the retained executable. Both verifiers were distinct from the source author and from each other. The evidence level is **locally verified**. The Windows instance's intended target role and physical console identity remain unconfirmed. [Feasibility plan](001-windows-video-feasibility.md) · [C++ reference ADR](../adr/0001-rust-engine-cpp-reference.md)

## Artifact and build reproduction

The source is draft PR #4 head `25a07073b80dcb94a72fade13e16389e180a7f21`. Compare the SHA-256 values before building and before running. [Draft PR #4](https://github.com/lhajoosten/stream-io/pull/4) · [Exact source and README](https://github.com/lhajoosten/stream-io/tree/25a07073b80dcb94a72fade13e16389e180a7f21/prototypes/windows-api-probe)

| File | SHA-256 |
| --- | --- |
| `windows_preflight.cpp` | `3e6704b6af740b67185e55708be47c38e09315454b34cb9ab71c444712fa4e4b` |
| `README.md` | `bce799069c7aba1fd5d8a3a9b30fd1d06c071516d4f83ebd695efa4fbbe76b8d` |
| `windows_preflight.exe` (526,003 bytes) | `03522ef781e529805cdcbfee620d58c81eb14f0af727fefec0f1b5819c7abfe5` |

Use Ubuntu 24.04.5 LTS x86-64. The recorded build used WSL2 kernel `6.18.58.1-microsoft-standard-WSL2`, GCC `13-posix` targeting `x86_64-w64-mingw32`, and GNU linker and objdump `2.41.90.20240122`. Set `PROBE_SOURCE` to the absolute path of the verified C++ file. From a fresh staging directory, use the signed Ubuntu Noble release's Universe binary-amd64 index. The observed uncompressed index SHA-256 was `687ffc969e7700137677b9cfe2f614ee2d638052a91a7c9bf31f3f6a3040a99a`, verified against the signed `InRelease` (archive key fingerprint `F6ECB3762474EDA9D21B7022871920D1991BC93C`). Run `apt-get --print-uris download` with the exact package list below and write each reported SHA-512 and corresponding `.deb` filename as an entry in `packages.sha512`. The original seven-entry manifest had SHA-256 `40646f94eb3e6dd62ae2519b6166580b1f8c125f25ec448c024760b3d7d5ae6d`. Stop if package verification fails.

```sh
(
set -eu
apt-get -o Acquire::Retries=0 -o Acquire::http::Timeout=15 download \
  g++-mingw-w64-x86-64-posix=13.2.0-6ubuntu1+26.1 \
  gcc-mingw-w64-x86-64-posix=13.2.0-6ubuntu1+26.1 \
  gcc-mingw-w64-x86-64-posix-runtime=13.2.0-6ubuntu1+26.1 \
  gcc-mingw-w64-base=13.2.0-6ubuntu1+26.1 \
  binutils-mingw-w64-x86-64=2.41.90.20240122-1ubuntu1+11.4 \
  mingw-w64-common=11.0.1-3build1 \
  mingw-w64-x86-64-dev=11.0.1-3build1
sha512sum -c packages.sha512
mkdir toolchain out
for package in ./*.deb; do
  dpkg-deb -x "$package" toolchain
done
toolchain_root="$PWD/toolchain/usr"
"$toolchain_root/bin/x86_64-w64-mingw32-g++-posix" -B"$toolchain_root/bin/" \
  -v -std=c++20 -Wall -Wextra -Werror -O2 -static -mconsole "$PROBE_SOURCE" \
  -o out/windows_preflight.exe \
  -Wl,--major-image-version,0,--minor-image-version,1,--no-insert-timestamp \
  -ldxgi -ld3d11 -lmfplat -lole32 > build.log 2>&1
sha256sum out/windows_preflight.exe
"$toolchain_root/bin/x86_64-w64-mingw32-objdump" -f -p out/windows_preflight.exe
)
```

Both compiles exited 0. Changing only the output filename for the second build yielded a byte-identical file by `cmp` and SHA-256. PE inspection reported PE32+ (`0x20b`), AMD64 (`0x8664`), Windows console subsystem (`3`) and image version `0.1`. The complete DLL import set was `d3d11.dll` (`D3D11CreateDevice`), `dxgi.dll` (`CreateDXGIFactory1`), `KERNEL32.dll`, `MFPlat.DLL` (`MFStartup`, `MFShutdown`), `msvcrt.dll` and `ole32.dll` (`CoInitializeEx`, `CoUninitialize`).

## Local Windows execution

The independent runtime verifier hash-checked the retained artifact. A mode-`600` copy failed before startup. A mode-`700` scratch copy matched the original byte for byte and ran through WSL2 on the local Windows instance. The verifier checked the executable hash before each run and after the sequence. Each row used a fresh process with a 20-second deadline. `A` and `O` are indices taken from the same listing. Output identifiers and adapter identifiers stayed local.

| Arguments to `windows_preflight.exe` | Exit | Observed result |
| --- | --- | --- |
| `--probe --list` | 0 | One hardware adapter and one desktop-attached output, no other lines. The output belonged to the sole adapter. |
| `--probe --adapter A --output O --output-adapter A --mf` | 0 | Reported device and output matched the selection. `d3d11=ok video_interface=ok feature_level=0xB000` (11.0) and `com=ok mf_startup=ok mf_shutdown=ok`. |
| `--probe --adapter 4294967295 --output O` | 3 | Empty stdout. Sole stderr line `error stage=adapter-unavailable`. |
| `--probe --adapter A --output 4294967295 --output-adapter A --mf` | 4 | Empty stdout. Sole stderr line `error stage=output-unavailable`. |
| `--probe --adapter A --output O --output-adapter A --mf` | 0 | Repeated the initial success with the same selection, feature level and API statuses. |

The selected device used the enumerated adapter and exposed `ID3D11VideoDevice`. The COM success path in this source calls `CoUninitialize` after the Media Foundation shutdown attempt. Capture, codec capability and use, presentation, and timing remain open. [Feasibility experiment and acceptance](001-windows-video-feasibility.md#native-experiment) · [Playable LAN acceptance](../spec/001-playable-lan.md#acceptance)

## Native target evidence still required

Identify the approved Windows builder and confirm the two intended physical consoles. Build the exact reviewed source with the approved Visual Studio 2022 Build Tools 17.14, MSVC v143 14.44 and Windows SDK 10.0.26100 servicing versions. Record the exact compiler, linker and SDK package provenance, binary SHA-256, PE machine and imports. Then run the role-specific sequence as an ordinary user on the RTX 4080 host and intended laptop, including an independent rerun on each console. Record Windows builds, GPUs and drivers, architecture, output routing, feature level, exit codes, and the laptop's COM/MF results. A laptop with a different architecture needs the corresponding reviewed native binary. Both the MSVC build and the two intended-device checks remain open. [Approved preflight P1–P3](002-windows-feasibility-preflight.md) · [Exact target console recipe](https://github.com/lhajoosten/stream-io/blob/25a07073b80dcb94a72fade13e16389e180a7f21/prototypes/windows-api-probe/README.md#target-console-checks)
