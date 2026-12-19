# Source ownership and migration boundaries

This inventory describes commit `4801c69125996c9eb6074d420c68cddca369b80d` and guides consumers of the current source layout. Production means an input to an installed role or a separately operated product. Shared means an input used by more than one such path or by production and verification. Experimental means a bounded probe or fixture. Historical means compatibility with earlier source revisions or recorded methods. A directory can contain more than one category. A staged source file is not necessarily compiled, and a compiled program is not necessarily shipped.

## Prototype inventory

| Tree | Ownership and evidence |
| --- | --- |
| [account-service](../prototypes/account-service/README.md) | Production for the optional separately operated account service. Its HTTP and browser tests are in the [account guide](../apps/laptop/account-tests/README.md). It is not required for device pairing or installed LAN playback. |
| [lan-video-contract](../prototypes/lan-video-contract/README.md) | Experimental loopback contract and replay fixture. Its Cargo tests exercise stub access units. The [setup-test guide](../prototypes/lan-video-contract/setup-test/README.md) builds the session crate’s `setup-test` Windows binaries for a separate synthetic setup trial. |
| [windows-api-probe](../prototypes/windows-api-probe/README.md) | Shared diagnostic. Hardware packaging compiles and includes the preflight program. Its API checks do not prove capture. |
| [windows-dxgi-capture](../prototypes/windows-dxgi-capture/README.md) | Shared diagnostic and production dependency. Hardware packaging compiles the routing-only probe, while `encode/display_policy.hpp` includes `host_routing.hpp`. The portable suite also tests routing. |
| [windows-audio](../prototypes/windows-audio) and [windows-input](../prototypes/windows-input) | Production for separate attended audio and input checks, not the default view-only video path. Hardware packaging builds their output and input binaries. Their standalone Cargo tests and session gameplay tests cover different boundaries. |
| [windows-surface-fixture](../prototypes/windows-surface-fixture/README.md) and [windows-surface-clip-fixture](../prototypes/windows-surface-clip-fixture/README.md) | Experimental owned-window proofs. The guides use fixtures under `tests/fixtures`, a pinned external Wry checkout and a disposable VM. They are not the installed shell. |
| [windows-video](../prototypes/windows-video) | Mixed production, shared and experimental inputs described below. The entire tree is staged by the first-run kit, but this alone does not make every file a compiled or shipped input. |

### Windows video at target level

- **Production and shared.** Hardware packaging compiles `encode/share.cpp` for the default and 1440, 1440-120, 1600-120 and 1800-120 profiles. The kit also compiles `encode/main.cpp` for `video-encode.exe`. Both use `conversion/synthetic_nv12.cpp` and `pattern/pattern.cpp`. Decoder builds use `decode/main.cpp` and profile-specific output names. The role inventory and pins determine which executables enter each deliverable, not the source directory name. See [build commands](../tools/windows-hardware/src/build.rs), [kit build](../tools/first-run-kit/src/build.rs) and [inventory](../tools/windows-hardware/src/lib.rs).
- **Shared headers and tools.** Encoder and decoder include `decode/live_h264.hpp`, and the decoder's `player_window.hpp` includes `present/owned_window.hpp`. `decode/pre_eos_contract.hpp` reaches `fixture_index.hpp`. Trace headers, pattern and conversion code also cross target boundaries. The [decoder tools](../prototypes/windows-video/decode/Cargo.toml) provide the build implementation used by the kit as well as standalone checks. Treat transitive includes and build-time Rust dependencies as part of the production graph even where their directories contain experiments.
- **Experimental.** `conversion` and `pattern` include portable probes and tests alongside compiled shared inputs. `decode` contains fixture, continuous, GPU and presentation checks alongside the installed decoder. `encode` includes local display and policy checks alongside share and synthetic entry points. `present`, `inbox-h264`, `native-pane-four`, `fixture-gen` and the root fixture checker provide separate proofs or fixture tooling. The [portable CMake targets](../native/windows-video/CMakeLists.txt) and each subdirectory guide identify their entry points. A test target compiling a header does not prove that a particular runtime mode ships.
- **Historical compatibility.** The kit's decoder builder retains a `decode/build_target.cmd` fallback for archived revisions lacking the current Rust builder. Current source need not contain that script. The [fixture guide](../prototypes/windows-video/README.md) records an earlier feasibility method. Retain the ability to build supported historical revisions rather than assuming today's paths and builder existed there.

The kit [archives](../tools/first-run-kit/src/stage.rs) the host, laptop UI and full video tree from the requested Git revision. The hardware builder adds its own source inputs, including routing, audio and input. Compare actual build commands, transitive includes, role inventories and executable pins before claiming that a staged file ships. `tests/CMakeLists.txt` and `native/windows-video/CMakeLists.txt` compile portable checks, not the installer.

## Roles and dependency ownership

`apps/laptop` names the shared UI and Tauri package, not an exclusive laptop role. Both installed shortcuts launch [first run](../crates/session/src/first_run.rs), which opens the [setup window](../apps/laptop/src-tauri/src/bin/setup_window.rs) with a role. The shared [React setup entry](../apps/laptop/src/setup/main.tsx) and [home controller](../apps/laptop/src-tauri/src/bin/setup_window/home.rs) present and authorize role-specific actions. The standalone laptop shell has a separate [entry point](../apps/laptop/src-tauri/src/main.rs). `crates/session` owns the shared session library and declares the host and pairing binary paths under `apps/host`. The setup window selects `setup-window`, which enables session `setup-test` and `live-test`. The standalone shell defaults to `native-session`. Session features and Windows-specific dependencies belong to its [manifest](../crates/session/Cargo.toml), and UI shell features belong to the [Tauri manifest](../apps/laptop/src-tauri/Cargo.toml).

At this revision Git tracks 21 Cargo manifests and 17 Cargo locks. The [test workspace](../tests/Cargo.toml) has one root and three members that share its lock. `crates/windows` is resolved through consumers and has no separate tracked lock. Other standalone manifests retain their own locks. The [production workspace template](../tools/production-workspace/workspace.toml) generates another workspace containing session, Windows and Tauri packages from committed sources. Its staging tool copies the laptop lock to the generated root. Release archives still use role-specific standalone manifests and locks. This generated Rust workspace is not an inventory of native C++ build inputs.

### Tracked Cargo lock owners

Each row names the directory containing `Cargo.lock` and the manifest or workspace that uses it when invoked as the root. A path dependency resolves under the invoking root’s lock, so the same package can appear in several locks.

| Lock root | Root consumer |
| --- | --- |
| `apps/laptop/src-tauri` | Laptop Tauri package and generated production workspace lock copy. |
| `crates/session` | Session library and its host, pairing and feature-gated binaries. |
| `crates/session/tests/runner` | Standalone session fixture runner. |
| `prototypes/lan-video-contract/rust` | Loopback replay contract and staged-process runner. |
| `prototypes/windows-audio` | Audio fixture package. |
| `prototypes/windows-audio/output` | Audio output binary. |
| `prototypes/windows-input` | Input fixture binary. |
| `prototypes/windows-video/decode` | Decoder build and check tools. |
| `prototypes/windows-video/fixture-gen` | Video fixture generator. |
| `prototypes/windows-video/present` | Presenter fixture tooling. |
| `tests` | Browser, preview-policy and replay workspace members. |
| `tools/commit-title-check` | Commit and PR title checker. |
| `tools/first-run-kit` | First-run kit, including its decoder-tools and windows-packages path dependencies. |
| `tools/latency-score` | Latency scoring tool. |
| `tools/production-workspace` | Production workspace staging tool. |
| `tools/windows-hardware` | Hardware packaging, including first-run-kit and windows-packages path dependencies. |
| `tools/windows-packages` | Windows archive and package tooling. |

The [source selector](../tools/windows-packages/src/lib.rs) inspects tracked manifests at the requested revision. It requires exactly one host path from `crates/session` and the historical `prototypes/lan-video-contract/native-session`, and exactly one laptop path from `apps/laptop` and the historical `prototypes/laptop-client-ui`. It also detects the selected laptop's native Vite configuration. The [package tests](../tools/windows-packages/tests/preview.rs) exercise historical and current combinations. These historical names identify archived inputs and need not exist in the current tree.

## Gate a future video move

1. Record the exact source revision and enumerate compiled translation units, transitive includes, profile defines, Cargo path dependencies, staged archives and role inventories. Preserve the shared routing, fixture, presentation, tracing and codec dependencies. Update every consumer together only after agreeing on the destination and ownership.
2. Before moving, capture baseline portable CMake/CTest and relevant decoder, encoder and Rust tool checks from [CONTRIBUTING](../CONTRIBUTING.md#verify-the-change). Repeat them after the move. Exercise negative fixtures and profile variants as well as successful builds.
3. Build the first-run kit and both hardware role packages on the pinned Windows toolchain. Compare selected source revisions, effective compiler flags, profiles, executable names, pins, inventory, notices and package contents. Verify installer and role smoke checks against the resulting artifacts. Byte-for-byte parity requires controlled toolchains and inputs, so report any differences and their causes rather than assuming matching paths imply matching binaries.
4. Exercise archived source builds that use both the current builder and the historical script fallback. Confirm source discovery and packaging work at those revisions. Do not remove compatibility merely because the current tree builds.
5. Run native Windows checks and the applicable approved hardware acceptance from the [hardware guide](release/hardware-test-guide.md). Portable checks and package-plan tests cannot establish actual capture, decode, presentation or installed behavior. Keep the matched prior pair available for rollback.

## Repeatable measurements and limits

From the repository root, `git rev-parse HEAD`, `git ls-files | wc -l`, `git ls-files '*Cargo.toml' | wc -l` and `git ls-files '*Cargo.lock' | wc -l` describe tracked inventory at a revision. At the base above they return 600 tracked files, 21 manifests and 17 locks. These counts do not measure complexity or executable dependencies. For each manifest, `cargo +1.100.1 metadata --format-version 1 --no-deps --frozen --manifest-path <path>` reports its declared targets, features and direct dependencies. Inspect resolved graphs and feature combinations separately. CMake target definitions, compiler command construction, source archives and includes are needed for native and cross-process edges. A symbol index can help find callers, but misses generated artifacts, command strings, driver behavior and package membership. Counts are descriptive baselines, not quality thresholds.

The Linux x86_64 baseline used Rust 1.100.1 at the stated commit. Frozen metadata was collected for all tracked manifests. The generated workspace was staged, fetched and used to build the release host package on Linux. Kit, hardware, packages and title-check tool tests passed with 14, 34, 11 and 6 tests respectively. Those tests include command-plan fixtures and do not establish Windows build or package parity. Windows targets, installers and hardware were not verified by that baseline.

### Source complexity comparison

The [Source complexity workflow](../.github/workflows/source-complexity.yml) pins Lint Gate to `9d31705b5de3a2829b42fd2be9bda4894845a9e3`. Its `complexity / complexity` job uses the [strict policy](../.lint-gate/policy.json). Any cyclomatic complexity, cognitive complexity, nesting depth or parameter count violation fails the job. Pull requests into `main` require this job to pass. The separate [App check](../.github/workflows/lint-gate-app-publisher.yml) remains advisory. Resolve any review conversations it opens before merging.

The policy covers Rust, TypeScript and TSX in `apps/**`, `crates/**` and `prototypes/account-service/**`, including tests in those paths. It also covers Rust sources and tests under `tests/replay/**`, `tools/first-run-kit/**` and `tools/latency-score/**`. It excludes dependency, target and distribution directories. The cyclomatic complexity limit is 12 for all three languages. TypeScript and TSX also have a cognitive complexity limit of 12. All three allow at most three levels of nesting and five parameters. There are no baseline exceptions. C++, the remaining prototype trees and other `tools/**` paths are outside this measurement. Check cross-process dependencies and package membership separately.

Build the scanner from the pinned Lint Gate commit with `cargo build --locked --bin lint-gate`. Run the resulting binary from the Stream I/O root. The PR job reads the base branch policy, so validate and scan the candidate directly whenever the policy changes.

```sh
lint-gate validate --root .
lint-gate scan --root . --format text
```

For a repeatable comparison, use clean trees at the exact base and candidate commits. When reproducing a PR run, use the merge candidate checked out by CI. Run the scanner with those paths and full SHAs.

```sh
lint-gate compare --base-root /path/to/base --root /path/to/candidate \
  --base-revision "$BASE_SHA" --candidate-revision "$CANDIDATE_SHA"
```

Record the scanner SHA, both source SHAs, policy and output, including diagnostics and comparison coverage. The comparison uses the base tree's policy for both scans. Compare only complete scans with matching scope and scanner version, and investigate excluded or unparsed files. A manual workflow run scans the selected revision using its own policy.
