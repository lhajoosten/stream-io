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
the worktree root with Rust 1.100.1, the version pinned in Windows CI.
The workspace lives under `tests/` because Rolling Release treats a root Cargo
manifest as a release input.

```bash
cargo test --manifest-path tests/Cargo.toml --workspace --frozen
```

To build the production host and laptop Rust packages together, prepare a
workspace from the current Git commit. Use Rust 1.100.1, Git and tar, and
choose a fresh output directory for each snapshot.

```bash
cargo +1.100.1 run --frozen --manifest-path tools/production-workspace/Cargo.toml -- .swarm/build/production
cargo +1.100.1 fetch --locked --manifest-path .swarm/build/production/Cargo.toml
```

On Windows, use the Node and npm versions pinned in `apps/laptop`. Run
`npm ci --ignore-scripts` and `npm run build:native` in the snapshot's
`apps/laptop` directory. Then build from the worktree root in an x64 MSVC
developer shell.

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
