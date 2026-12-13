# Windows connection preview packages

For the installable gaming PC and laptop builds, see [Windows hardware installers](windows-hardware.md). The workflow below only handles the older connection test. Its checksum filename conflicts with the installers’ release assets.

[Windows connection preview](../../.github/workflows/windows-packages.yml) builds two **unsigned, portable Windows x64 ZIPs**. They exercise one owner-approved, mutually authenticated connection. No video, audio, input, discovery, automatic enrollment, installer, updater or background service is included. Physical acceptance remains open under the [Playable LAN spec](../spec/001-playable-lan.md#acceptance).

[Rolling Release](rolling-release.md) owns the changelog, tag and GitHub Release. This workflow can attach files to an existing release only. **Keep uploads disabled.** Merging an ordinary PR, creating a tag or publishing a GitHub Release grants no authority to upload these ZIPs.

| Download | Executables |
| --- | --- |
| `stream-io-host-preview-<tag>-windows-x64.zip` | `stream-io-host.exe` and `stream-io-pair.exe` for the gaming PC |
| `stream-io-client-preview-<tag>-windows-x64.zip` | `stream-io-laptop-shell.exe` for the laptop, with the native session menu |
| `SHA256SUMS.txt` | SHA-256 of both ZIPs |

Each ZIP also contains exactly `README.txt`, `LICENSE.md`, `THIRD-PARTY-NOTICES.txt` and `BUILD.json`. The latter records role, tag, source and workflow commits, run URL, build settings, Cargo lock digest and SHA-256 of each executable and the notices. The version comes from the release tag. The embedded prototype version may differ.

The builder copies `LICENSE.md` from the exact source revision. The current
[MIT License](../../LICENSE.md) covers original code and documentation.
See [license scope](../../README.md#license) for exclusions. Check older
releases against their own terms. The approval steps below govern official
Stream I/O distribution.

## Rehearse without uploading

1. Package-related PRs targeting `main` run offline tests and build the PR merge revision. For the repository's `refactor/finish-language-consolidation` PR, the checks and build use the exact PR head for migration evidence. To rehearse a **released** revision after this workflow lands, open **Actions → Windows connection preview → Run workflow** on protected default `main`. Enter the exact `vX.Y.Z` tag and independently reviewed 40-character lowercase landing SHA. Leave **publish** unchecked. For example, `v0.2.0` corresponds to `b64709c4cccd48824e863baf29d590e621617610`. Verify current metadata before use.
2. Require a green **check** job. Manual runs check the release record and first parent against the history of the workflow commit on main. The published release name, tag, target SHA and lightweight tag reference must agree. Drafts and prereleases fail. A skipped job does not count.
3. Require a green **build** on GitHub-hosted `windows-2022`. The workflow compiles the pinned Rust packaging tool from its tools checkout. A separate checkout at the validated source SHA supplies both Cargo projects. The builder uses Rust 1.100.1, [MSVC 14.44 and SDK 10.0.26100.0](../../.github/scripts/stream-io-msvc.cmd), a locked fetch and frozen release builds with default features disabled. Only the client enables `native-session`. For source revisions with `vite.native.config.ts`, the workflow uses that revision’s pinned Node and npm versions and runs `npm ci --ignore-scripts --no-audit --no-fund` and `npm run build:native` in that revision’s laptop app directory before Cargo. The client embeds the static HTML and generated Tailwind stylesheet, including its MIT license. Older releases embed their checked-in assets directly. No fixture, setup test, probe, private profile or debug file is staged.
4. Review the dependency imports, unsigned status, SHA-256 values and the generated notice inventory. The builder checks PE32+ AMD64 and console or GUI identity, then rereads the ZIPs and checks canonical bytes, exact file lists, provenance and hashes. Both rehearsal paths skip artifact upload and **publish**. No downloadable file is retained.

Reproduce the offline checks from the repository root with Git, Rust 1.100.1, rustfmt, Clippy and actionlint. These use synthetic PE headers, disposable Git revisions and an in-memory GitHub API. They never run a packaged program or use a token.

```sh
cargo +1.100.1 fetch --locked --manifest-path tools/windows-packages/Cargo.toml
cargo +1.100.1 fmt --check --manifest-path tools/windows-packages/Cargo.toml
cargo +1.100.1 clippy --frozen --all-targets --manifest-path tools/windows-packages/Cargo.toml -- -D warnings
cargo +1.100.1 test --frozen --manifest-path tools/windows-packages/Cargo.toml
actionlint .github/workflows/windows-packages.yml
```

## Public uploads require separate authorization

Before enabling anything, review the exact workflow and release commits, tag protections, current assets, runner evidence, clean Windows tests and owner authorization for public unsigned previews. Keep the main branch protected. Confirm only authorized maintainers can dispatch the workflow or change repository variables. Confirm Actions allows the pinned checkout and artifact actions and the publisher's scoped contents write permission.

**Binary redistribution review is outstanding.** Preserve the license and third-party notices for the exact build. The builder inventories Windows Cargo metadata, including build tools, and copies crate-root license, copyright and notice texts where supplied. For `v0.2.0`, [pinned supplements](../../tools/windows-packages/licenses/README.md) include the missing license texts for `selectors` 0.41.0 and three `webview2-com` crates. Other missing crate-root texts stop packaging. Verify all corresponding source and notice obligations before distribution. Review nested licenses, Rust runtime, WebView2 loader, app assets and any VC runtime requirements separately. Add required supplements through a reviewed change and repeat rehearsal. Automated collection does not establish redistribution rights.

Only after approval for a specific tag and SHA may a maintainer set the repository variable `WINDOWS_PREVIEW_UPLOAD_ENABLED` to exactly `true` and repeat the manual dispatch with **publish** checked. Leave the variable absent or false otherwise. This also authorizes an Actions artifact readable by repository readers, retained for one day. Immutable releases are refused. Per-tag concurrency serializes runs.

The Windows job stays read-only and receives no publication credential. A separate Ubuntu job gets `contents: write` via the workflow token. It checks out the original main workflow commit, downloads only the named artifact from this run and validates the build's checksum-file digest, ZIP bytes and source provenance. It never executes the downloads. It checks the release ID, metadata and tag again before each upload, compares existing assets by exact name, state, size and SHA-256, adds missing ZIPs then checksums, and verifies the final inventory. It cannot atomically lock the tag and all three assets. Inspect the result on GitHub and restore the variable to false after the approved operation.

### Recovery

- Stop on a missing or moved tag, changed release, unexpected digest, incomplete upload, policy block or missing rights. Disable future uploads and check any running jobs separately. Preserve the run URL, revision, release ID and expected digests. Never delete or overwrite a conflicting asset, move a tag or change release immutability to force a retry.
- A network failure can leave a public partial set. With authorization still valid and the original artifact available, **rerun only the failed publish job in the same workflow run**. It skips byte-identical assets. A fresh dispatch changes the run recorded in each ZIP. Rebuilding can also change the executables. If the artifact expired, different bytes exist, or the release is inconsistent, stop for owner review and plan a new release if needed. Rolling Release retries do not repair desktop assets.
- Verify all three downloads against the successful build log before using them. A digest checks byte identity. It provides no publisher authentication. Check the ZIPs before extraction, use new separate folders, then compare every executable against `BUILD.json` and the trusted run. Expect `NotSigned`. Stop on any discrepancy or endpoint warning.

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath .\SHA256SUMS.txt
Get-Content -LiteralPath .\SHA256SUMS.txt
Get-FileHash -Algorithm SHA256 -Path .\stream-io-*-preview-*-windows-x64.zip
# After verifying and extracting one ZIP, run inside its new folder
Get-Content .\BUILD.json
Get-FileHash -Algorithm SHA256 -Path .\*.exe
Get-AuthenticodeSignature -FilePath .\*.exe | Select-Object Path, Status
```

Device use requires [physical preflight](../operations/physical-test-handoff.md) and an existing pair approved on both devices on a private LAN. The ZIPs omit [First Run](../../crates/session/FIRST-RUN.md). For a new pair, use First Run from the same reviewed revision on both devices and confirm **Paired here** on each. Follow the [connection and revocation guide](../../crates/session/WINDOWS-LAB.md). Use matching builds, ordinary users, owner-only NTFS profiles and Evergreen WebView2 on the laptop. Never bypass Windows trust warnings. Disconnecting or removing a ZIP does not revoke a pairing.

## Build the native laptop shell locally

The [ordinary laptop workflow](../../.github/workflows/laptop-client-windows-shell.yml) builds the default native connection shell and exercises the session menu. Its [Tauri configuration](../../apps/laptop/src-tauri/tauri.conf.json) disables bundling. The [native startup smoke](../../apps/laptop/tests/windows-shell/Invoke-LaptopShellSmoke.ps1) requires an eligible hosted desktop and may report **NOT RUN**.

Start from an exact reviewed commit in a clean, restricted checkout. Use Windows x64, the versions in [`.nvmrc`](../../apps/laptop/.nvmrc) and [`package.json`](../../apps/laptop/package.json), an x64 Visual Studio 2022 developer prompt with MSVC **14.44** and Windows SDK **10.0.26100.0**, and the Rust toolchain pinned in [`rust-toolchain.toml`](../../apps/laptop/src-tauri/rust-toolchain.toml). The current pins are Node **24.22.3**, npm **11.19.1**, and Rust **1.100.1**. Confirm that the toolchain outputs are the expected native x64 ones before building. Use already provisioned, approved tooling rather than installing into a recipient’s machine.

From the repository root in that developer prompt, run each line and stop on failure. Use a new local Cargo target directory, outside cloud sync. If the chosen directory already exists, stop and select a fresh one before Cargo runs. Clearing `TAURI_CONFIG` prevents inherited overrides; do not edit the committed configuration for this build.

```bat
git rev-parse HEAD
git status --short
echo %VCToolsVersion% %WindowsSDKVersion%
node --version
npm --version
cd apps\laptop
npm ci --ignore-scripts --no-audit --no-fund
npm run build:native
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

## Private handoff

For separately authorized private testing, use the approved access-controlled channel. Keep the public upload variable disabled.

| Area | Acceptance before private handoff |
| --- | --- |
| Package contents | Stage from an empty directory with an exact allowlist: intended executable, necessary redistributable app-local files if any, a quick-start/known-limits file, the project license and its scope, and required third-party notices. Verify third-party redistribution rights and inspect executable dependencies; never copy DLLs from an arbitrary machine. Do not copy a full checkout, source/cache/debug output, machine-local config, identity/certificate private keys or credentials, existing profiles, device lists, logs, or captured media. |
| Safe defaults | Launch as an ordinary user. Verify that launching the client leaves it disconnected until the user explicitly starts the connection test. The host must not start capture, register a service or startup task, open inbound firewall rules, require administrator rights, or change Windows trust policy by default. Pairing, listening on the approved LAN, capture, input, and machine changes require their own explicit scope. Never make a missing prerequisite a reason to bypass endpoint policy. |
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

1. **Baseline.** Prepare an approved clean x64 test PC or disposable Windows VM, ordinary-user test account and a non-synced test directory. Record OS build, role, tested app/runtime versions, package digest, and whether the test is offline. Snapshot the VM before runtime/installer tests. Use the test profile and leave the client disconnected during the shell startup check.
2. **Fresh install or extract.** Verify the digest and signature status before using the package. Extract to a new versioned folder or, for a future installer, run the approved signed installer. Launch and verify actual controls, close and relaunch, and check that no unexpected service, startup item, firewall rule, persistent background process or machine-wide configuration was introduced. Test each role separately on approved devices.
3. **Upgrade and rollback.** Keep the previous approved download/digest and documented application-owned data location. For portable versions, test side by side before replacing anything. For an installer, prove a clean previous-to-new upgrade with test state and a recovery path from an interrupted or failed upgrade. Close the app, restore the previous approved version and any compatible backup for a rollback test; if downgrade would be unsafe after a schema change, record that and use the separately tested restore path. Revalidate startup, clean close and the role-specific baseline.
4. **Uninstall.** Remove only the test version’s portable folder or use the signed installer’s documented uninstall route. Verify declared app files, shortcuts and owned processes are gone. Verify the policy for preserving or explicitly purging the app’s data separately; never delete existing user profiles, keys or shared runtimes, including Evergreen WebView2. Check that rollback still works after uninstall when that route is supported.
5. **Record and contain.** Keep test summaries private and do not attach full device diagnostics, paths, local addresses, secrets, or media. If distribution must stop, revoke access to the bad package and identify its version/digest privately, keep copies for approved diagnosis, and redeploy only a separately verified last-known-good build.

## Proposed signed installers

Choose **one** client installer format after the portable preview is validated: Tauri’s NSIS setup executable for a straightforward interactive installer, or its WiX MSI when managed deployment is a demonstrated requirement. Neither is configured today. A future host may need a different installer/build system; do not assume the Tauri bundler packages a host. Review install scope (prefer per-user where appropriate), app identity and versioning, upgrade/uninstall semantics, redistributable licensing, and the WebView2 engine policy. Evaluate offline dependency installation separately from ordinary program startup. Do not introduce a fixed runtime until its security-update ownership and size tradeoff are accepted. [Tauri Windows installer guidance](https://v2.tauri.app/distribute/windows-installer/)

Before approval to deliver, verify Authenticode on the final executable(s) and installer with the approved publisher and timestamp policy, retain hashes for the signed bytes, and run the complete clean Windows matrix including without a developer toolchain. Signing credentials live only in the approved restricted signing service/environment, never in the repo, artifact, logs or ordinary PR jobs. Signing does not guarantee that endpoint reputation warnings disappear. Do not enable unattended installation, autoupdate or public release as part of this stage. [Tauri Windows signing guidance](https://v2.tauri.app/distribute/sign/windows/)

## Troubleshooting

| Symptom | First safe check |
| --- | --- |
| Windows refuses to start the file | Check expected role, x64 target, exact digest, approved signer/status and endpoint policy. Stop if blocked. Record the loader error; never disable Defender or SmartScreen. |
| Window opens blank or closes early | Verify the actual Evergreen Runtime version and fresh test profile, then confirm the build revision and mode. Rebuild the connection HTML and stylesheet with `npm run build:native` before compiling the shell. A headless or inaccessible desktop can make an optional smoke report **NOT RUN** rather than a runtime pass. Do not reset a real user’s profile to diagnose a hosted fixture. |
| Works on a builder, fails on clean Windows | Check PE architecture and dependency imports, SDK versus target OS assumptions, and actual WebView2/VC runtime availability. If an app prerequisite is confirmed, use its approved official installer or package policy; never grab an arbitrary missing DLL. |
| Local build succeeded but there is no installer | Expected: bundling is disabled. The executable is under `%CARGO_TARGET_DIR%\x86_64-pc-windows-msvc\release`; this workflow does not emit a setup file or upload it. |
| Connection shell starts with no video | The connection preview tests the encrypted session without media. Use the role-specific [hardware test kit](hardware-test-guide.md) for view-only desktop sharing. |

**Open decisions:** authorized recipients and private channel, supported Windows builds and architectures, version/app IDs and storage paths for real host/client, dependency and notice inventories, installer format and install scope per role, Evergreen remediation policy, publisher/timestamp/revocation plan, and upgrade/data ownership. Keep these open until approved and tested. No delivery date or Windows support guarantee is implied by this runbook.
