# Windows native packaging and private delivery

## Status and scope

Stream I/O does **not** ship a Windows host/client package, installer, or updater today. The current native app artifact is the **x64 laptop demo executable**, with React built locally into the Tauri shell. It has no live video, host discovery, pairing, or remote control. The [Tauri configuration](../../prototypes/laptop-client-ui/src-tauri/tauri.conf.json) explicitly disables bundling. Windows host, encoder and decoder feasibility binaries are **probes**; none is a redistributable host app.

The [Windows workflow](../../.github/workflows/laptop-client-windows-shell.yml) builds and hashes an AMD64 GUI PE without packaging or uploading it. Its optional [startup smoke](https://github.com/lhajoosten/stream-io/pull/69) is a separate check on an eligible hosted desktop and may report **NOT RUN**. Neither successful build nor launch is evidence of real Windows-to-Windows streaming. Use the [Playable LAN spec](../spec/001-playable-lan.md#acceptance) for device and product acceptance.

Ordinary PR merges do not authorize packaging, signing, distribution, a release-proposal merge, or publication. The [Rolling Release runbook](rolling-release.md) governs that separate release workflow; this guide does not change it.

## Build the existing laptop demo locally

Start from an exact reviewed commit in a clean, restricted checkout. Use Windows x64, the versions in [`.nvmrc`](../../prototypes/laptop-client-ui/.nvmrc) and [`package.json`](../../prototypes/laptop-client-ui/package.json), an x64 Visual Studio 2022 developer prompt with MSVC **14.44** and Windows SDK **10.0.26100.0**, and the Rust toolchain pinned in [`rust-toolchain.toml`](../../prototypes/laptop-client-ui/src-tauri/rust-toolchain.toml). The current pins are Node **24.22.3**, npm **11.19.1**, and Rust **1.100.1**. Confirm that the toolchain outputs are the expected native x64 ones before building. Use already provisioned, approved tooling rather than installing into a recipient’s machine.

From the repository root in that developer prompt, run each line and stop on failure. Use a new local Cargo target directory, outside cloud sync. If the chosen directory already exists, stop and select a fresh one before Cargo runs. Clearing `TAURI_CONFIG` prevents inherited overrides; do not edit the committed configuration for this build.

```bat
git rev-parse HEAD
git status --short
echo %VCToolsVersion% %WindowsSDKVersion%
node --version
npm --version
cd prototypes\laptop-client-ui
npm ci --ignore-scripts --no-audit --no-fund
npm run build
cd src-tauri
set "TAURI_CONFIG="
set "CARGO_TARGET_DIR=%TEMP%\stream-io-shell-%RANDOM%-%RANDOM%"
rustc -vV
cargo --version
cargo fmt --check
cargo fetch --locked --target x86_64-pc-windows-msvc
cargo test --frozen --release --target x86_64-pc-windows-msvc
cargo build --frozen --release --target x86_64-pc-windows-msvc
git diff --exit-code -- Cargo.lock
dumpbin /headers "%CARGO_TARGET_DIR%\x86_64-pc-windows-msvc\release\stream-io-laptop-shell.exe"
dumpbin /dependents "%CARGO_TARGET_DIR%\x86_64-pc-windows-msvc\release\stream-io-laptop-shell.exe"
powershell -NoProfile -Command "Get-FileHash -LiteralPath (Join-Path $env:CARGO_TARGET_DIR 'x86_64-pc-windows-msvc\release\stream-io-laptop-shell.exe') -Algorithm SHA256"
```

Record the exact revision and tool versions, the executable’s AMD64 / PE32+ / GUI identity, any non-system dependencies, and its SHA-256. These inputs make the build procedure repeatable; do not claim independent byte-identical builds without comparing them. This procedure only builds and inspects the shell. Launch it only in a separately approved test environment. It builds no installer and does not run capture or modify Windows settings.

## Proposed stage 1: private portable x64 preview

Start with a **client-only** portable demo if approved. Add a **separate** host package only once there is a real reviewed host entry point and matching client protocol; label both as previews until the physical acceptance gates pass. Keep direct build outputs distinct from packaging. Example names: `stream-io-client-preview-<version>-windows-x64.zip` and, later, `stream-io-host-preview-<version>-windows-x64.zip`. Do not replace an already approved asset under the same name and version.

| Area | Acceptance before private handoff |
| --- | --- |
| Package contents | Stage from an empty directory with an exact allowlist: intended executable, necessary redistributable app-local files if any, a quick-start/known-limits file, and required third-party notices. Verify third-party redistribution rights and inspect executable dependencies; never copy DLLs from an arbitrary machine. Do not copy a full checkout, source/cache/debug output, machine-local config, identity/certificate private keys or credentials, existing profiles, device lists, logs, or captured media. |
| Safe defaults | Launch as an ordinary user. The client demo stays offline. A future host must not start capture, register a service or startup task, open inbound firewall rules, require administrator rights, or change Windows trust policy by default. Pairing, listening on the approved LAN, capture, input, and machine changes require their own explicit scope. Never make a missing prerequisite a reason to bypass endpoint policy. |
| Runtime | Test the client with an existing **Evergreen WebView2 Runtime** and record the actual runtime version separately from Edge or the OS version. Test the missing/blocked-runtime path on a disposable VM; it should stop with clear remediation and no hidden download. A separately approved offline setup can use Microsoft’s official x64 Evergreen Standalone Installer. Keep OS, GPU/driver, Media Foundation and any VC runtime requirements evidence-led; do not claim broad Windows compatibility based on hosted CI. [WebView2 distribution](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution) |
| Provenance and checksums | Record role, version, architecture, approved commit, build run, toolchain and lockfiles, allowed inventory, and actual test outcomes. Hash the final archive **and** payload executables, after any signing and before upload. Compare the delivered bytes against a trusted digest obtained through the approved private channel. SHA-256 checks identity, not who produced the file; verify publisher separately for signed assets. An unsigned build is a test preview only and must be allowed by the recipient’s policy. |
| Delivery | Use an owner-approved, access-controlled location for explicitly named testers. Check access as an intended recipient and with a nonauthorized identity before sharing. Publish no public release, artifact link, updater feed, or permanent anonymous URL. Record recipients, digest, expiration/revocation and last-known-good version in the private handoff. |

On the approved clean test PC, these first commands inspect an already obtained package and an extracted executable, not execute them. Use the expected filenames and values from the private handoff:

```powershell
Get-FileHash -LiteralPath '.\stream-io-client-preview-<version>-windows-x64.zip' -Algorithm SHA256
Get-FileHash -LiteralPath '.\stream-io-laptop-shell.exe' -Algorithm SHA256
Get-AuthenticodeSignature -LiteralPath '.\stream-io-laptop-shell.exe' |
    Select-Object Status, SignerCertificate, TimeStamperCertificate
```

For a signed build, require a valid signature and the expected publisher identity carried separately in the approved release record. A digest mismatch, unexpected signer, missing file, or policy block is a stop, not an instruction to bypass trust warnings. [PowerShell Authenticode inspection](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.security/get-authenticodesignature)

## Clean Windows test and recovery

1. **Baseline.** Prepare an approved clean x64 test PC or disposable Windows VM, ordinary-user test account and a non-synced test directory. Record OS build, role, tested app/runtime versions, package digest, and whether the test is offline. Snapshot the VM before runtime/installer tests. Do not use the owner’s daily profile or connect to a real host for the offline shell test.
2. **Fresh install or extract.** Verify the digest and signature status before using the package. Extract to a new versioned folder or, for a future installer, run the approved signed installer. Launch and verify actual controls, close and relaunch, and check that no unexpected service, startup item, firewall rule, persistent background process or machine-wide configuration was introduced. A host later requires distinct approved device tests; opening the client is not a host test.
3. **Upgrade and rollback.** Keep the previous approved download/digest and documented application-owned data location. For portable versions, test side by side before replacing anything. For an installer, prove a clean previous-to-new upgrade with test state and a recovery path from an interrupted or failed upgrade. Close the app, restore the previous approved version and any compatible backup for a rollback test; if downgrade would be unsafe after a schema change, record that and use the separately tested restore path. Revalidate startup, clean close and the role-specific baseline.
4. **Uninstall.** Remove only the test version’s portable folder or use the signed installer’s documented uninstall route. Verify declared app files, shortcuts and owned processes are gone. Verify the policy for preserving or explicitly purging the app’s data separately; never delete existing user profiles, keys or shared runtimes, including Evergreen WebView2. Check that rollback still works after uninstall when that route is supported.
5. **Record and contain.** Keep test summaries private and do not attach full device diagnostics, paths, local addresses, secrets, or media. If distribution must stop, revoke access to the bad package and identify its version/digest privately, keep copies for approved diagnosis, and redeploy only a separately verified last-known-good build.

## Proposed stage 2: signed installers

Choose **one** client installer format after the portable preview is validated: Tauri’s NSIS setup executable for a straightforward interactive installer, or its WiX MSI when managed deployment is a demonstrated requirement. Neither is configured today. A future host may need a different installer/build system; do not assume the Tauri bundler packages a host. Review install scope (prefer per-user where appropriate), app identity and versioning, upgrade/uninstall semantics, redistributable licensing, and the WebView2 engine policy. Evaluate offline dependency installation separately from ordinary program startup. Do not introduce a fixed runtime until its security-update ownership and size tradeoff are accepted. [Tauri Windows installer guidance](https://v2.tauri.app/distribute/windows-installer/)

Before approval to deliver, verify Authenticode on the final executable(s) and installer with the approved publisher and timestamp policy, retain hashes for the signed bytes, and run the complete clean Windows matrix including without a developer toolchain. Signing credentials live only in the approved restricted signing service/environment, never in the repo, artifact, logs or ordinary PR jobs. Signing does not guarantee that endpoint reputation warnings disappear. Do not enable unattended installation, autoupdate or public release as part of this stage. [Tauri Windows signing guidance](https://v2.tauri.app/distribute/sign/windows/)

## Troubleshooting

| Symptom | First safe check |
| --- | --- |
| Windows refuses to start the file | Check expected role, x64 target, exact digest, approved signer/status and endpoint policy. Stop if blocked. Record the loader error; never disable Defender or SmartScreen. |
| Window opens blank or closes early | Verify the actual Evergreen Runtime version and fresh test profile, then confirm the executable was built after `npm run build` from the exact checkout. A headless or inaccessible desktop can make an optional smoke report **NOT RUN** rather than a runtime pass. Do not reset a real user’s profile to diagnose a hosted fixture. |
| Works on a builder, fails on clean Windows | Check PE architecture and dependency imports, SDK versus target OS assumptions, and actual WebView2/VC runtime availability. If an app prerequisite is confirmed, use its approved official installer or package policy; never grab an arbitrary missing DLL. |
| Local build succeeded but there is no installer | Expected: bundling is disabled. The executable is under `%CARGO_TARGET_DIR%\x86_64-pc-windows-msvc\release`; this workflow does not emit a setup file or upload it. |
| App starts but there is no host/stream | Expected for the current offline demo. Verify the candidate’s role and feature scope; do not open a port or start a probe to make the demo connect. |

**Open decisions:** authorized recipients and private channel, supported Windows builds and architectures, version/app IDs and storage paths for real host/client, dependency and notice inventories, installer format and install scope per role, Evergreen remediation policy, publisher/timestamp/revocation plan, and upgrade/data ownership. Keep these open until approved and tested. No delivery date or Windows support guarantee is implied by this runbook.
