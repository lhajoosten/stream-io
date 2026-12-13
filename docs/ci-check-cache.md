# Caching pull request checks

These read-only checks share the [native cache action](../.github/actions/native-cache/action.yml).
It separates Cargo intermediates from final targets with `CARGO_BUILD_BUILD_DIR`.
Alongside crates.io downloads and index data, it keeps only third-party build directories
selected from the supplied lockfiles.
The jobs still run their locked Cargo commands, build the local code and run the checks on every hit.
Changes to the action trigger all seven workflows on pull requests and pushes to main.

| Checks | Reuse and invalidation |
| --- | --- |
| Laptop client Windows shell | One release cache for the three matrix variants. Only the default variant saves, after building both ordinary and unstable Tauri dependencies. The status and private preview binaries keep their separate output paths. The key covers the toolchain file, MSVC and status build scripts, workflow, manifests and shell lock. |
| Hosted Wry geometry and pane clip | Both examples use the same pinned upstream checkout, target and debug dependencies. Hash both recipes, the MSVC script and the checked-out Wry manifest and lock. Always stage and compile each example and build the clip adapter from source. |
| Synthetic audio | Linux shares one debug build directory between native-session and the audio output crate, with both locks in the key. Windows caches the output crate's dependencies separately. The standalone clock uses only the standard library. |
| Synthetic input | A separate Windows debug cache covers its locked Windows and native-session dependencies. |
| Loopback replay and Windows authenticated loopback | The Python tests invoke Cargo to compile the native certificate generator. Cache its debug dependencies separately for Linux and Windows. Each run builds the generator and creates fresh disposable identities outside the cache. |

The recipe includes the workflow, pinned Rust target and version, profile, relevant manifests,
lockfiles and any MSVC setup script used. Changes to ordinary application sources can reuse
the same dependencies. Cargo checks fingerprints for the requested features.
A changed runner or Cargo home path can cause Cargo to rebuild after a cache hit.
PR reruns can use their own cache or a matching main cache. GitHub restricts a cache
created on a pull request merge ref to that pull request.

## Where a cache adds little

The TypeScript quality job installs both packages from their frozen pnpm lockfiles.
The local browser suite uses the pinned Chromium headless shell. [Playwright advises against browser
caching](https://playwright.dev/docs/ci#caching-browsers) because restoring the archive
can take as long as downloading the browser. The hosted MSVC fixtures, standalone
Rust policy test, runner smoke, title checks and portable checks have no substantial
locked dependency compilation to reuse. They continue to build and check current sources.
Publishing and packaging do not consume these caches.

## Check a change

Run `actionlint` and compare two successful runs on the same PR revision, starting
with an unused dependency key. Check that the second run restores the key, skips
compilation of unchanged registry crates and still compiles the project crates.
Compare whole-job durations including cache transfer. For the shell matrix, verify
all three PE checks and the separate probes. For loopback, verify the certificate
test still runs. Change a lock or build recipe to check that the affected key changes.
