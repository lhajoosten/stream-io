# Installer lifecycle checks

The [read-only workflow](../../.github/workflows/installer-lifecycle.yml) runs on
a fresh GitHub-hosted Windows Server 2022 VM for changes to these tools, the
workflow or the MSVC setup script on PRs into `main` and pushes to `main`.
It publishes nothing. It uses the real installation directories and HKCU
registrations. Use the workflow on a disposable runner only.

The job compiles the original [pre-brand template](installer-lifecycle-legacy.iss)
from `88fcefc` and the [current template](installer.iss) with the runner's Inno
Setup 6. The four test installers contain an inert app marker and the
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
hosted desktop may have no focus. It reads the high-contrast setting without
changing it. A timeout fails the job. No desktop screenshots, global input,
application launches, network pairing or uploads are involved.

## Checks on an interactive Windows desktop

Use clean disposable VMs already configured for light, dark and high contrast,
including 100%, 150% and 250% scaling. Record Windows and Setup versions, role,
theme, scale and observations. Use verified installers from the same build.
These checks require a human observer and remain separate from CI.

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
