# Rust dependency caching in CI

The native session and private first-run rehearsal share one Windows cache key.
A successful native run on `main` can seed the PR-only rehearsal. A PR can
also populate its own merge-ref cache for reruns. If both jobs miss and race
to save the same immutable key, the first writer wins. Cargo builds any
missing profiles, features or crates normally.

The key covers OS, architecture, toolchain and target, build family and
profiles, the cache action, MSVC setup, both workflows, the staging script,
and both Rust manifests and locks. Source-only edits keep the key.
There are no fallback keys. The kit also uses setup-node's lockfile-based npm
download cache. Both jobs still fetch locked dependencies and run their full
build and verification commands.

## What crosses runs

The [composite action](../.github/actions/native-cache/action.yml) selects
public crates.io index and download directories. It redirects Cargo 1.100
intermediates via `CARGO_BUILD_BUILD_DIR` under runner temp. On save and
restore, it selects only `[<target>/]<profile>/build/<package>` directories
for crates.io packages in the specified locks. A name also used by a local
or other-source package is excluded. This retains dependency build scripts,
fingerprints and libraries. Project crates, incremental directories, final
targets, test state and Cargo credentials stay outside the archive.

Use this action only for unprivileged CI. Restored dependencies contain
executable code. GitHub restricts PR cache writes to their merge ref.
The kit still stages tracked files in a fresh directory, builds offline into
a fresh target directory, pins its own helpers and verifies its inventory.
The cache action runs only in CI jobs that explicitly call it. Publication
and hardware builds must keep their clean builds independent of this cache.

## Verifying reuse

- Run `python -I -B -m unittest discover -s .github/actions/native-cache -v`
  to check the save and restore boundaries with synthetic files.
- On a new key, inspect the cache miss, compilation and the selected directory
  count at save. Rerun the same successful revision and inspect the matching
  key and restored count. Compare the Cargo compilation logs, job timings
  and archive size. Check that the Stream I/O crates still compile and that
  the native tests, PE hashes and kit inventory checks run on the warm build.
- A lockfile or toolchain change must miss. After a Cargo upgrade, verify
  the split build directory layout and a nonzero selection on a cold run.
  A cache hit alone does not demonstrate compiler reuse. Changing absolute
  Cargo home or runner temp paths can also make Cargo rebuild dependencies.
