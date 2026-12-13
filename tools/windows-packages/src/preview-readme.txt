Stream I/O | {label} | {tag} | unsigned Windows x64 preview

Test a connection only. No video, audio, input, discovery or automatic setup.
Use matching host and client builds from {revision}.
Check the ZIP against SHA256SUMS.txt and the trusted build record. After
extracting to a new folder, compare executable hashes with BUILD.json.
Run as an ordinary user only where unsigned software is allowed. Stop on
any mismatch or policy warning. The laptop requires Evergreen WebView2.

Before launch, obtain owner approval for both devices and the private LAN.
These ZIPs require an existing pair approved on both devices. They do not
include First Run. For a new pair, use First Run from the same reviewed
revision on both devices. Confirm "Paired here" on each before testing.
Follow the access, recovery and revocation instructions for this build at
https://github.com/{REPOSITORY}/blob/{revision}/{host}/WINDOWS-LAB.md
Keep each owner-only NTFS profile on its own device. Never share keys or
profiles. Stop if the guide is unavailable or either approval is missing.

1. On the gaming PC, open stream-io-pair.exe. Check for "Approval saved
   here". Choose No to keep the pairing and review local setup.
2. On the laptop, open stream-io-laptop-shell.exe. Choose
   Native session (no media) > Refresh local pairing.
   The menu shows "PC availability unchecked" even after local approval.
   Rename this PC changes only the local display name.
   If approval is missing, stop and use Pairing instructions and recovery.
3. On the gaming PC, open stream-io-host.exe. It starts idle. Choose
   Wait for laptop. Within 60 seconds choose Connect to paired gaming PC
   on the laptop. For another attempt, reopen the host and choose
   Wait for laptop again.
4. Choose Disconnect on the laptop to end the test or Stop on the PC to
   interrupt it. The session expires after two minutes. Disconnecting
   and removing the extracted files both preserve approval.

To remove the PC, disconnect first and wait for all laptop sessions to end.
Choose Forget this PC in the laptop menu. No is the default and keeps the
pairing. Yes revokes approval on this laptop only and clears the local name.
To revoke on the gaming PC, reopen stream-io-pair.exe. From "Approval saved
here", choose Yes to review revocation and confirm separately. To pair again,
revoke on both devices and use First Run with a fresh code on both.
Never clear a profile for recovery.

See LICENSE.md from the source revision for the original project code and
documentation. These terms exclude Stream I/O brand assets (including logos,
wordmark and app icon), trailer and poster. No trademark rights are granted.
Third-party material retains its own terms. See THIRD-PARTY-NOTICES.txt.
