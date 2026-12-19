# Contributing to Stream I/O

For a suspected vulnerability, follow the [security policy](SECURITY.md).
Keep details out of public issues, comments and pull requests.

For other bugs and feature requests, use the [issue forms](https://github.com/lhajoosten/stream-io/issues/new/choose).
Omit credentials, pairing material, private addresses and unredacted logs
or captures.

Use one issue and one focused pull request for a change that can be reviewed
and reproduced on its own. The first product objective and its acceptance
criteria are in the [playable LAN spec](docs/spec/001-playable-lan.md).

## Before editing

1. Read the [repository constitution](AGENTS.md), including its
   [coordination rules](AGENTS.md#coordination) and
   [engineering gates](AGENTS.md#engineering-and-evidence). Coordinate the
   objective, base revision, allowed write paths, and required evidence
   before starting. The [ownership guide](OWNERS.md) explains who makes
   scope and acceptance decisions.
2. Use a scoped branch and preserve unrelated changes. Put new worktrees
   under `.worktrees/` and never reuse a worktree with an active writer.
   For a new O001 task, for example:

   ```bash
   git fetch origin
   mkdir -p .worktrees
   git worktree add -b o001/my-task .worktrees/my-task origin/main
   ```

3. Keep the change within the approved experiment. Treat capture, media
   transport, pairing and remote input as separate capabilities. Ask before
   expanding device access, collecting real desktop content or changing
   network exposure.

## Licensing contributions

Submit original code and documentation under the [MIT License](LICENSE.md).
Check that you have the right to contribute the work on those terms.
Identify any third-party material in your pull request, cite its source
and terms, and preserve the applicable notices. See the [license scope](README.md#license)
for exclusions, including brand assets and promotional media.

## Verify the change

For the installed streaming path, start with the [system map and change impact](docs/architecture.md) and [single-machine replay](tests/replay/README.md).

Run the local suites that cover the affected entry points. Use a disposable
Windows VM for tests that open owned windows, run installer lifecycles, or use
test profiles and registrations. For changes to physical capture, presentation,
audio or input, use approved target devices for hardware acceptance.

Run the [strict source complexity checks](docs/source-ownership.md#source-complexity-comparison)
for Rust and TypeScript changes in the selected paths. The GitHub Actions job
`complexity / complexity` checks the full selected tree, including tests.

### Portable C++ and Rust

Run the repository's portable suite from the root of your worktree. It requires
CMake and CTest 3.20 or newer, a build tool such as Make, Rust 1.100.1, and a
C++17 compiler that accepts GCC-style options. Set `CXX` before configuring
to select the compiler. If you use rustup, set `RUSTUP_TOOLCHAIN=1.100.1` in
your environment for all four commands.

```bash
cargo fetch --locked --manifest-path tools/latency-score/Cargo.toml
cmake -S tests -B .swarm/build/portable -DCMAKE_BUILD_TYPE=Release
cmake --build .swarm/build/portable --config Release
ctest --test-dir .swarm/build/portable --build-config Release --output-on-failure
```

Run the portable Rust preview diagnostics and lifecycle policy tests from
the worktree root with Rust 1.100.1.
The workspace lives under `tests/` because Rolling Release treats a root Cargo
manifest as a release input.

```bash
cargo +1.100.1 fmt --manifest-path tests/Cargo.toml --all --check
cargo +1.100.1 clippy --manifest-path tests/Cargo.toml --workspace --frozen --all-targets -- -D warnings
cargo test --manifest-path tests/Cargo.toml --workspace --frozen
```

The Linux Quality workflow also runs the session and setup window checks below.
Install `unzip` for the diagnostic export test, which reads the generated ZIP
with an independent archive reader.
These do not replace the native Windows checks described later in this guide.

```bash
cargo +1.100.1 fetch --locked --target x86_64-unknown-linux-gnu --manifest-path crates/session/Cargo.toml
cargo +1.100.1 fetch --locked --target x86_64-unknown-linux-gnu --manifest-path apps/laptop/src-tauri/Cargo.toml
cargo +1.100.1 test --frozen --manifest-path crates/session/Cargo.toml --lib --features loopback-fixture,live-test,setup-test
cargo +1.100.1 test --frozen --manifest-path apps/laptop/src-tauri/Cargo.toml --features setup-window --bin stream-io-setup-window
```

### Laptop UI and accounts

Use the Node and pnpm versions pinned in `apps/laptop/.nvmrc` and
`apps/laptop/package.json`. From the worktree root on Linux or WSL, install
dependencies and Playwright's pinned Chromium headless shell. If Chromium's
system libraries are missing, use Playwright's `install --with-deps` on a
disposable test environment, or supply an installed Chromium binary through
`PLAYWRIGHT_CHROMIUM_EXECUTABLE` as described in the account test guide.

```bash
(cd apps/laptop && pnpm install --frozen-lockfile --ignore-scripts)
(cd prototypes/account-service && pnpm install --frozen-lockfile --ignore-scripts)
(cd apps/laptop && pnpm exec playwright install --only-shell chromium)
cargo +1.100.1 fetch --locked --manifest-path tests/Cargo.toml
cargo +1.100.1 test --frozen --manifest-path tests/Cargo.toml -p stream-io-browser-tests --test accounts --test browser -- --ignored --nocapture
```

The `accounts` target checks the real HTTP service from Rust with disposable
SQLite databases and loopback SMTP. It also runs the service's in-process
configuration, simulated clock and warning tests. The `browser` target runs
lint, format, unit tests and the normal build, then uses headless Chromium for
setup, mocked account controls and a real account journey over loopback SMTP.
See the [account test guide](apps/laptop/account-tests/README.md) for precise
fixtures and individual commands.

To opt in to Husky’s pre-commit hook in a Git clone, run the following
command from the worktree root after installing laptop dependencies. Each
commit runs the laptop’s Oxlint and Oxfmt checks.

```bash
pnpm --dir apps/laptop run hooks:install
```

### Audio, input, pairing and replay

Before frozen Cargo tests, fetch each manifest's dependencies with
`cargo +1.100.1 fetch --locked --manifest-path <manifest>`. Add
`--target x86_64-pc-windows-msvc` when preparing native Windows builds. Use a
native C compiler for `ring`. On Windows, run from an x64 MSVC 14.44 developer
prompt with SDK 10.0.26100.0.

The commands below cover the replay contract, session library, disposable
session runner, audio clock, audio output and input fixture. The Linux Quality
workflow runs these tests and runner modes, with the synthetic live mode in a
separate parallel job for measuring its cost. It fetches each manifest with
`--target x86_64-unknown-linux-gnu`. These portable tests do not replace native
Windows or hardware checks.

```text
cargo +1.100.1 test --frozen --manifest-path prototypes/lan-video-contract/rust/Cargo.toml
cargo +1.100.1 test --frozen --manifest-path crates/session/Cargo.toml --lib --features loopback-fixture
cargo +1.100.1 run --frozen --manifest-path crates/session/tests/runner/Cargo.toml
cargo +1.100.1 run --frozen --manifest-path crates/session/tests/runner/Cargo.toml -- --first-run
cargo +1.100.1 run --frozen --manifest-path crates/session/tests/runner/Cargo.toml -- --setup-handoff
cargo +1.100.1 run --frozen --manifest-path crates/session/tests/runner/Cargo.toml -- --control
cargo +1.100.1 run --frozen --manifest-path crates/session/tests/runner/Cargo.toml -- --audio
cargo +1.100.1 run --frozen --manifest-path crates/session/tests/runner/Cargo.toml -- --gameplay
cargo +1.100.1 run --frozen --manifest-path crates/session/tests/runner/Cargo.toml -- --live-test
cargo +1.100.1 test --frozen --manifest-path prototypes/windows-audio/Cargo.toml
cargo +1.100.1 run --frozen --manifest-path prototypes/windows-audio/Cargo.toml --quiet
cargo +1.100.1 test --frozen --manifest-path prototypes/windows-audio/output/Cargo.toml --bin stream-io-audio-output
cargo +1.100.1 test --frozen --manifest-path prototypes/windows-input/Cargo.toml --bin stream-io-input-fixture
```

Run standalone Rust format and Clippy checks for affected manifests and build
the audio-output and input binaries on Windows with `cargo +1.100.1 build
--frozen --manifest-path <manifest>`. The Windows builds and tests cover
WASAPI linkage and hidden User32 controls. Run `cargo +1.100.1 run --frozen
--manifest-path crates/session/tests/runner/Cargo.toml -- --gameplay` on Linux
for mock audio endpoints, grants, device-loss handling and timing.

Use `-- --first-run` and `-- --live-test` with the session runner for the
disposable first-run and synthetic session modes with mock codec binaries.
Use the native Windows toolchain separately to check Windows linkage. The
[Windows lab guide](crates/session/WINDOWS-LAB.md) covers release/no-window
builds, feature combinations and local pairing. The [replay guide](prototypes/lan-video-contract/README.md)
covers pinned optional media cases. Replay with disposable identities and
owned-pair revocation checks exercise loopback boundaries.

### Windows kits, shells and probes

- The Linux Quality workflow runs the portable packaging tests below with Rust
  1.100.1. Fetch each manifest's locked dependencies before running its tests.
  These tests do not replace the Windows checks that follow.

  ```bash
  cargo +1.100.1 fetch --locked --manifest-path tools/first-run-kit/Cargo.toml
  cargo +1.100.1 fetch --locked --manifest-path tools/windows-hardware/Cargo.toml
  cargo +1.100.1 fetch --locked --manifest-path tools/windows-packages/Cargo.toml
  cargo +1.100.1 test --frozen --manifest-path tools/first-run-kit/Cargo.toml
  cargo +1.100.1 test --frozen --manifest-path tools/windows-hardware/Cargo.toml
  cargo +1.100.1 test --frozen --manifest-path tools/windows-packages/Cargo.toml
  ```

  The [first-run kit procedure](docs/release/first-run-kit.md) stages both kit
  roles at the exact revision and verifies their nine executable hashes.
  [Role package and ingest procedures](docs/release/windows-packaging.md)
  cover the separate Desktop (Host) and Laptop packages. The [installer
  lifecycle guide](tools/windows-hardware/installer-lifecycle.md) lists the
  cancel, upgrade, decline and removal checks for both roles and the real
  per-user state they exercise.
- Build the laptop production and setup variants with the pinned Node/pnpm,
  `pnpm run build:native` and `pnpm run build:setup` from `apps/laptop`.
  Run `cargo +1.100.1 test --frozen --release --target x86_64-pc-windows-msvc
  --manifest-path apps/laptop/src-tauri/Cargo.toml --features native-session`.
  Repeat with `--features setup-window --bin stream-io-setup-window` instead
  of `--features native-session`. From `apps/laptop`, run
  `node tests/windows-shell/build-assets.ts verify-metadata` after the native
  page build. Follow the [local Windows shell proof](apps/laptop/tests/windows-shell/README.md)
  to build the hash-checked status audit asset, run `audit.test.ts` and
  exercise the five native shell proof modes in a disposable Windows VM.
- Use the [API preflight build and PE inspection](prototypes/windows-api-probe/README.md#clean-x64-build)
  and [DXGI routing probe](prototypes/windows-dxgi-capture/README.md#build-and-smoke)
  for compile, import and metadata-only checks. Build the [software inbox H.264
  probe](prototypes/windows-video/inbox-h264/README.md) on Windows for the
  actual Media Foundation transforms. Use the [synthetic presenter checks](prototypes/windows-video/present/README.md#build-and-check)
  and the [decoder's C++ and Rust checks](prototypes/windows-video/decode/README.md#portable-checks)
  for fixture validation before attempting Windows-only presentation.
- Use the [native pane](prototypes/windows-video/native-pane-four/README.md),
  [Wry geometry fixture](prototypes/windows-surface-fixture/README.md) and
  [Wry clip fixture](prototypes/windows-surface-clip-fixture/README.md) on a
  disposable interactive Windows VM. These checks use generated frames and
  intentionally owned windows.

### Production compile

To build the production host and laptop Rust packages together, prepare a
workspace from the current Git commit. Use Rust 1.100.1, Git and tar, and
choose a fresh output directory for each snapshot.

```bash
cargo +1.100.1 run --frozen --manifest-path tools/production-workspace/Cargo.toml -- .swarm/build/production
cargo +1.100.1 fetch --locked --manifest-path .swarm/build/production/Cargo.toml
```

On Windows, use the Node and pnpm versions pinned in `apps/laptop`. Run
`pnpm install --frozen-lockfile --ignore-scripts` and `pnpm run build:native`
in the snapshot's `apps/laptop` directory. Then build from the worktree root
in an x64 MSVC developer shell.

```bash
cargo +1.100.1 build --frozen --release --workspace --target x86_64-pc-windows-msvc --manifest-path .swarm/build/production/Cargo.toml
```

On Linux, build the host with the following command and use
`cargo metadata --frozen --format-version 1` with the same manifest to inspect
both packages.

```bash
cargo +1.100.1 build --frozen --release -p stream-io-native-session --manifest-path .swarm/build/production/Cargo.toml
```

The workspace shares the laptop's tracked lockfile. Release archives use
each role's standalone manifest and lockfile.

### Local titles

Check commit subjects against the target branch and validate the proposed pull
request title locally with Rust 1.100.1 and Git. The checker uses `HEAD` when
you omit the head revision. Use the actual target branch tip, including for a
pull request against a branch other than `main`.

```bash
cargo +1.100.1 run --frozen --manifest-path tools/commit-title-check/Cargo.toml -- origin/main
cargo +1.100.1 run --frozen --manifest-path tools/commit-title-check/Cargo.toml -- --title 'fix(session): reject expired enrollment'
cargo +1.100.1 test --frozen --manifest-path tools/commit-title-check/Cargo.toml
```

Then run the smallest check that exercises the changed entry point. The
[offline fixture guide](prototypes/windows-video/fixture-gen/README.md) has a
software-decode and reproducibility recipe. The
[Windows preflight](prototypes/windows-api-probe/README.md) and
[DXGI metadata probe](prototypes/windows-dxgi-capture/README.md) describe their
own native build and run steps.

Validate changes to the remaining workflows with `actionlint .github/workflows/*`.
Check required status checks in branch protection before integration.

Report the exact revision, commands, environment and observed result.
Separate portable or simulated outcomes, hosted compile results, native
observations and target-hardware evidence. A native device claim needs an
approved run on the intended hardware with the OS build, adapter and driver,
relevant display or topology settings, and enough detail to repeat it.
Record which checks could not run. Use the
[evidence labels](AGENTS.md#evidence-labels) consistently.

Use synthetic media and approved clean interactive outputs. Do not commit
credentials, raw desktop captures, personal data or full transcripts. Keep
temporary local evidence out of Git; add only durable methods and approved,
sanitized results to `docs/`. The coordinator owns canonical operational
records under `.swarm/`.

## Open and review a pull request

Use the [PR template](.github/pull_request_template.md). Link the issue, give
the smallest summary of what changed, and describe exclusions, risks and
actual verification. If any acceptance gate is still open, say which one
and what evidence is missing. Do not link a follow-up issue as closed by a
change that leaves its outcome unverified.

Have a different reviewer verify the exact PR head. Resolve blocking findings
and recheck meaningful changes. Follow the [integration rules](AGENTS.md#pull-request-integration)
and branch protection, including applicable checks and approvals. Do not
force-push shared branches or treat a green build as permission to publish
a release. Releases and deployments have separate owner approval.
