# Installer lifecycle checks

Run `cargo +1.100.1 test --frozen --manifest-path tools/windows-hardware/Cargo.toml`
for the installer policy, accessibility defaults and mocked lifecycle.
The `lifecycle <source>` form retains the GitHub-hosted Windows job guard.

## Hosted rehearsal

The manual [Windows installer rehearsal](../../.github/workflows/windows-rehearsal.yml)
runs on protected `main` in `lhajoosten/stream-io`. It checks out the dispatch
revision and derives a `hardware-preview-<first 12 SHA characters>` tag. One
disposable Windows runner builds the unsigned-preview unified installer, checks
its inventory and hashes, then installs and removes each role without launching the apps.
A separate clean runner executes `lifecycle <source>` with synthetic fixtures
for cancellation, upgrades and removal. The workflow publishes and uploads
nothing and does not access physical devices. Inspect the job logs for the
revision and results; this rehearsal does not replace the interactive or
hardware acceptance checks below.

## Run the automated lifecycle locally

Use a fresh disposable x64 Windows VM with an unlocked interactive desktop
and a new local standard-user account. Use the VM's console and fixed local
drives. Keep real profiles, paired devices, installation artifacts and
credentials outside the VM. The explicit `--isolated-vm` flag confirms the
operator selected this environment. The fixtures use the current user's real
program directories, Start menu and HKCU registration.

Install Inno Setup 6 in the default Program Files (x86) location and the
Visual Studio 2022 x64 C++ tools and Windows SDK in their Program Files
locations. From an unelevated x64 Visual Studio developer prompt at the root
of the reviewed checkout, use an existing empty scratch directory on the
VM's fixed drive.

```bat
cargo +1.100.1 fetch --locked --manifest-path tools/windows-hardware/Cargo.toml --target x86_64-pc-windows-msvc
set "scratch=%USERPROFILE%\stream-io-lifecycle-scratch"
mkdir "%scratch%"
cargo +1.100.1 run --frozen --manifest-path tools/windows-hardware/Cargo.toml --target x86_64-pc-windows-msvc -- lifecycle "%CD%" --isolated-vm "%scratch%"
```

The runner checks the actual Windows profile folders, rejects redirection
and requires absent Stream I/O data, installation paths, shortcuts and
uninstall registrations before running the fixtures. It resolves the x64
compilers from the developer prompt's installed tool and SDK locations.
Record the checkout SHA, Windows build, Inno Setup and MSVC/SDK versions,
command, exit status and final receipt. A passing run leaves the scratch
parent empty and both roles removed. A failure can leave fixtures in the
disposable profile. Capture the diagnostics and reset the VM before retrying.

## What the proof exercises

The runner compiles the original [pre-brand template](installer-lifecycle-legacy.iss)
from `88fcefc` and the [current template](installer.iss) with Inno Setup 6.
The four test installers contain an inert app marker and the
real Start Here guide. The two current installers include an inert window
marker for the shortcut icon path, inert markers for that role’s motion
and desktop helpers and the real MSVC-built removal launcher.
This tests installation behavior with small fixtures. The
[hardware build](../../.github/workflows/windows-hardware.yml) checks the
complete payload and hashes separately.

- Cancel each current installer at its welcome screen and confirm that it
  leaves no installation, Start folder or registration.
- Install both old versions. Upgrade Desktop (Host), verify Laptop still has
  the old files and shortcut, then upgrade Laptop. Check that each upgrade
  replaces First Run with one **Stream-IO Host** or **Stream-IO Laptop**
  link to the local launcher with no arguments, the role’s working folder
  and icon index zero from the local setup window. Check for one removal
  shortcut targeting the uninstaller and a per-user entry targeting Inno.
  Silent installs skip the optional launch. The portable tests also check
  the Finish entry’s exact flags and guard, and matching app and installer
  icon files.
- Choose **No** at each real removal prompt, verify the installation still
  works structurally, then remove through the launcher's silent path. Verify
  the remaining role after the first removal. Check synthetic user files in
  each program directory and in `%LOCALAPPDATA%\StreamIO\Pair`.

The UI probe gives each process tree a private Windows job object and limits
messages to its own windows. It checks branded titles, role and retention
copy, keyboard tab stops, control bounds at the runner's DPI, and initial
focus on active windows. It reports inactive windows separately because the
desktop may have no focus. It reads the high-contrast setting without
changing it. A timeout fails the proof. No desktop screenshots, global input,
application launches, network pairing or uploads are involved.

## Checks on an interactive Windows desktop

Use clean disposable VMs already configured for light, dark and high contrast,
including 100%, 150% and 250% scaling. Record Windows and Setup versions, role,
theme, scale and observations. Use verified installers from the same build.
These checks require a human observer.

1. For each role, confirm the visible **Stream-IO Installer** title, role,
   readable text and buttons, and no clipped or overlapping controls. In high
   contrast, check Windows colors and readable instructions without artwork.
2. Use Tab and Shift+Tab to reach navigation controls. Check the visible focus
   indicator and screen reader announcements, including the guide, role and
   installation path. Use Escape to cancel, then repeat through **Install**.
3. On an ordinary interactive install, verify **Open Stream I/O** names
   the right role and starts unchecked. Choose **Finish** without checking
   it. No app should open. On the Start menu verify the branded app icon
   and role. A manually elevated install must omit the launch option.
4. Only with separate permission to run the app, verify the installed
   files per the [hardware guide](../../docs/release/hardware-test-guide.md).
   Test the Start menu shortcut, then the checked **Finish** option in
   a fresh install. Expect one role-specific window each time, no automatic
   pairing or stream. Close it before proceeding.
5. Check **Stream-IO Uninstaller** from that role's Start menu. Verify the
   role, retention warning, keyboard focus on **No**, and ability to decline.
   Reopen it and confirm removal. Check the completion message and Start
   shortcuts. Keep any real pairing credentials off these VMs.
