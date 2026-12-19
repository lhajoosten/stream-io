# Windows x64 hardware installers

These filenames apply to builds from this revision. For older downloads use the guide from their source commit.

Use the [hardware test guide](hardware-test-guide.md) for role selection, prerequisites, first run, pairing, limits and removal. These are **unsigned, per-user test previews** for owner-approved devices. Stop if endpoint policy or a Windows warning blocks them. No installer smoke test establishes playback, latency, input, audio or endurance on a real pair.

| File | Purpose |
| --- | --- |
| `Stream-IO-Setup.exe` | Choose **Gaming PC** for Host or **Laptop** for the viewer |
| `SHA256SUMS.txt` | SHA-256 of the unified installer |
| `INVENTORY.txt` | Full source commit, tag, target and hashes of each role's installed payload |

The installer name stays the same across builds. Download all three files from **one** successful build into an empty folder. Before installing, compare all three hashes to the **Verify unified installer** step of the trusted [Windows hardware installers workflow](../../.github/workflows/windows-hardware.yml) for the exact revision. Confirm the inventory matches that revision and tag and the installer hash matches the sums. SHA-256 identifies bytes. It does not authenticate a publisher.

```powershell
$installers = @('.\Stream-IO-Setup.exe')
Get-FileHash -Algorithm SHA256 -LiteralPath ($installers + '.\INVENTORY.txt' + '.\SHA256SUMS.txt')
Get-Content .\SHA256SUMS.txt
Get-Content .\INVENTORY.txt
Get-AuthenticodeSignature -LiteralPath $installers | Select-Object Path, Status
```

Expect `NotSigned`. The installer includes `Start-Here.txt`, `Hardware-Test-Guide.txt`, `LICENSE.md`, `THIRD-PARTY-NOTICES.txt` and the inventory. It creates per-user shortcuts. Verify the installed files for your role before launching. Installation does not start the app automatically, install prerequisites, change trust, open a listener, adjust the firewall or configure updates.

- Open **Stream-IO Host** or **Stream-IO Laptop** in the Start menu. The installer replaces only that role’s old First Run and legacy removal shortcuts. The branded app shortcut runs `stream-io-first-run.exe` without arguments. The launcher verifies the installed window and local codec before opening the role’s home screen.
- Interactive, non-elevated setup also offers **Open Stream I/O** on **Finish**. This option starts unchecked. Silent and elevated installs cannot launch the app.
- The **Stream-IO Uninstaller** shortcut opens `Stream-IO Uninstaller.exe`, which checks the local registration and launches the role’s Inno Setup uninstaller (`unins000.exe` on a clean installation). Removing the application does not revoke a pairing.

For a new pair, choose [Pair devices](hardware-test-guide.md#2-pair-with-a-six-digit-code) on both devices. Show the code on the gaming PC, enter it on the laptop, compare both screens and approve on each. LAN discovery is the default. Optional Bluetooth discovery still requires a private LAN. Pairing by code requires no OpenSSL installation, hash entry or file copying. The paired app opens to [view-only desktop sharing](hardware-test-guide.md#share-your-desktop-from-the-app). **Find displays** reads local metadata only. For repeated 1440p120 tests, use [Test series](hardware-test-guide.md#run-consecutive-tests-from-the-laptop). Single-session sharing waits for native approvals on both PCs and a separate confirmation of the monitor on the gaming PC. **Motion test** opens the generated presets. In this installed app, **Start live test** and **Start retry** each grant local permission for one generated test without another prompt. Keep the independent installer and payload checks above. Separate console tests still need verified hashes and approval.

Install both roles from this same verified build to use [paired desktop discovery](hardware-test-guide.md#prepare-the-desktop-connection). Keep a valid pairing when both enrolled LAN addresses still match. After approval, Host uses the first available UDP discovery port on its paired address from 49017, 40491, 30491, 20491 and 60491. The laptop authenticates the gaming PC's signed reply from that port and connects to the TCP port Windows assigned for the share. If a temporary inbound rule is needed, follow the linked guide to scope it to the installed Host program, the Private profile, the paired LAN addresses and those UDP ports. First-time code pairing, generated motion and separate console tests still use their fixed or configured endpoints. The disposable installer test checks the packages. Record desktop discovery and sharing separately on the two target Windows PCs.

The hardware builder compiles eleven helpers before the setup window. It passes their exact SHA-256 values only to the hardware window build. The host keeps display discovery in the 1080p encoder. The 1440p60 pair uses `/DSTREAM_IO_DESKTOP_1440=1`. The 120 fps pairs each use only `/DSTREAM_IO_DESKTOP_120=H` as the profile flag for every translation unit, where H is 1440, 1600 or 1800. All four dedicated pairs accept only supervised desktop streaming from a 2560 × 1440 source with matching approval on both PCs.

| Installed role and file | Window build variable | Use |
| --- | --- | --- |
| `host/video-encode.exe` | `STREAM_IO_HOME_ENCODE_SHA256` | Generated motion |
| `host/video-share.exe` | `STREAM_IO_SHARE_SHA256` | Display inventory and 1080p desktop |
| `host/video-share-1440.exe` | `STREAM_IO_SHARE_1440_SHA256` | Experimental 1440p60 desktop |
| `host/video-share-1440-120.exe` | `STREAM_IO_SHARE_1440_120_SHA256` | Experimental 2560 × 1440 at 120 fps |
| `host/video-share-1600-120.exe` | `STREAM_IO_SHARE_1600_120_SHA256` | Experimental 2880 × 1600 at 120 fps |
| `host/video-share-1800-120.exe` | `STREAM_IO_SHARE_1800_120_SHA256` | Experimental 2880 × 1800 at 120 fps |
| `laptop/video-decode.exe` | `STREAM_IO_SHARE_DECODE_SHA256` | Generated motion and 1080p desktop |
| `laptop/video-decode-1440.exe` | `STREAM_IO_SHARE_DECODE_1440_SHA256` | Experimental 1440p60 desktop |
| `laptop/video-decode-1440-120.exe` | `STREAM_IO_SHARE_DECODE_1440_120_SHA256` | Experimental 2560 × 1440 at 120 fps |
| `laptop/video-decode-1600-120.exe` | `STREAM_IO_SHARE_DECODE_1600_120_SHA256` | Experimental 2880 × 1600 at 120 fps |
| `laptop/video-decode-1800-120.exe` | `STREAM_IO_SHARE_DECODE_1800_120_SHA256` | Experimental 2880 × 1800 at 120 fps |

First Run separately pins the window and motion helpers. Staging and the disposable installation test check each role’s embedded hashes against its actual files. The [private first-run kit](first-run-kit.md) clears the hardware pins and omits the display encoders and all dedicated desktop decoders.

## Compare local downloads

Compare two current-format download folders without executing the installers. Set the folder paths and the expected tags and full lowercase source SHAs from trusted build records before running the command.

```sh
cargo +1.100.1 run --frozen --manifest-path tools/windows-hardware/Cargo.toml -- compare \
  "$LEFT_FOLDER" "$LEFT_TAG" "$LEFT_SHA" "$RIGHT_FOLDER" "$RIGHT_TAG" "$RIGHT_SHA"
```

The release verifier checks each folder against its expected identity. A successful comparison exits zero even when the packages differ. Read `Setup checksum differs` and `Payload hash differences` separately. The output lists each changed inventory entry by role, including notices and helpers. Invalid input produces an error and a nonzero exit status.

The inventory contains declared payload hashes. Compare downloads against trusted build evidence and retain the Windows installation and lifecycle checks. This command alone cannot establish provenance, embedded contents, compilation or runtime parity.

## How a release gets its downloads

1. [Rolling Release](rolling-release.md) owns release proposals, tags and publication. After a successful **Rolling Release** push run for protected default `main`, the separate Windows workflow reads that exact pushed commit. This works when the release was published through the repository App or the workflow token. It needs no App credentials. Ordinary merges leave `.rolling-release/review.json` unchanged and skip the Windows build. Failed runs, PR runs and manual Rolling Release retries do not trigger uploads.
2. **check** uses tools at the Windows workflow's protected `main` SHA. It requires a first-parent landing with its direct parent as the reviewed source, matching repository, branch and version, and installer tooling in the release tree. It checks GitHub's published release by tag. The name, `vX.Y.Z` tag, exact target SHA, lightweight tag and expected bot author must agree. Drafts, prereleases and immutable releases fail. Releases such as `v0.3.0` predate these installers and receive no backfill.
3. **build** checks out the validated source SHA and the exact packaging tools SHA in separate directories on a fresh GitHub-hosted `windows-2022` runner with read permission. Historical release trees supply their own manifests, lockfiles, code, installer definitions and notices. The workflow runs the pinned Rust packaging tools from the separate tooling checkout. It uses the source's Node and package-manager pins (pnpm for current sources, npm for historical sources), Rust 1.100.1, [MSVC 14.44 and SDK 10.0.26100.0](../../.github/actions/msvc/setup.ts) and the image's Inno Setup 6 compiler (6.3 or later in the 6.x series). It checks the compiler path and populates the frontend and Cargo caches using locked inputs before [building offline](../../tools/windows-hardware/src/build.rs) from a Git archive of the validated source. The build log records the host and laptop Cargo lock SHA-256 values. Each [installer build](../../tools/windows-hardware/installer.iss) logs and checks [the compiler’s `VER` value](https://github.com/jrsoftware/issrc/blob/is-6_7_1/ISHelp/ispp.xml#L2089) because Windows file metadata can report 0.0.0.0. The job tests staging with synthetic inputs and checks signing status. On the disposable runner it installs each role, checks payload hashes, shortcuts and registration, and verifies removal through the branded launcher. It does not pair devices or start a stream. Check the actual run for tool versions and results.
4. **publish** alone has `contents: write`. It checks out publication tools from the original protected `main` SHA, reads the three files from **this run only**, checks the manifest digest from **build** and repeats release validation. It never runs those files. It checks existing names, sizes, upload states and digests before writing, confirms the release ID and tag again before each upload, appends missing installers then inventory and sums, and verifies the final set. Identical assets stay in place. Conflicts stop the job. The workflow never deletes assets, edits release metadata or moves tags.

Keep `main` protected and permit the pinned actions and scoped workflow-token writes. The [older connection-only ZIP workflow](windows-packaging.md) stays disabled for uploads. Both use a file named `SHA256SUMS.txt`, so do not enable both for one release. Pausing the proposal workflow does not cancel already queued Windows runs. To stop further uploads, disable **Windows hardware installers** and inspect or cancel in-flight jobs separately.

## Preview and recovery

- Uploads are separate API requests. A network fault or race may leave a partial public set. Record the run, tag, commit, release ID and digests. If still authorized, **rerun the failed publish job in that same run** while its one-day artifact is available. It can skip byte-identical assets. A fresh build may produce different bytes even from the same commit.
- For a missed trigger, a recovered Rolling Release publication or a new build with no conflicting files, use **Actions → Windows hardware installers → Run workflow** on protected default `main`. Supply the existing exact tag and full lowercase release landing SHA. Leave **publish** unchecked to validate, build and test without retaining or posting downloads. For an authorized retry check **publish**. Runs for the same SHA serialize. Verify each downloaded asset against the successful build, including after any retry.
- Stop on conflicting bytes, incomplete upload states, a changed tag or release, missing rights or policy blocks. Preserve the evidence for owner review. Never delete or overwrite a conflicting asset to force a retry. If necessary plan a new reviewed release. A release upload and clean-machine verification are separate outcomes.

## Offline rehearsal

From the repository root with Git, Rust 1.100.1 and actionlint, run the disposable Git history, in-memory GitHub API and synthetic packaging tests. Populate Cargo's cache for the three locked tool manifests first. No token, Windows installation or real hardware is required.

```sh
cargo +1.100.1 test --frozen --manifest-path tools/first-run-kit/Cargo.toml
cargo +1.100.1 test --frozen --manifest-path tools/windows-packages/Cargo.toml
cargo +1.100.1 test --frozen --manifest-path tools/windows-hardware/Cargo.toml
actionlint .github/workflows/windows-hardware.yml
```

Review the notice inventory and redistribution terms for the actual build. Keep the clean Windows checks, installed-app behavior and [physical qualification](../operations/physical-test-handoff.md) separate from the hosted packaging result.
