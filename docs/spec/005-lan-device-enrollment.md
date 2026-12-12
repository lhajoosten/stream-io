# Owner-approved LAN device enrollment and revocation

[First Run](../../prototypes/lan-video-contract/native-session/FIRST-RUN.md) pairs one Windows gaming PC with one laptop. This is a prototype for the [playable LAN objective](001-playable-lan.md). Pairing authorizes a peer for subsequent authentication. Each test still needs its own approval. Enrollment sends no media and grants no capture, sound or input access.

## Trust boundary

Both owners are present, can compare screens directly and control their accounts, programs and local storage. Assume other clients on the private LAN can observe, inject, relay, replay or block traffic. A private IP address, a discovery message and a successful connection each provide **no proof of identity**. Avoid public networks, shared displays and compromised endpoints. There is no cloud account, router configuration, OS trust change or firewall automation.

## Discover one candidate

Choosing **Show code** opens a single-attempt TCP listener on the selected private gaming PC address (49018) for at most three minutes. The owner chooses the same discovery method on both devices.

- **LAN** is the default. While waiting, the PC announces a fixed invitation to its subnet on UDP 49017. Observers can see the source and that pairing is open. The announcement contains no code, key or device identifier.
- **Bluetooth** explicitly opts into Bluetooth Low Energy (BLE) discovery instead of UDP announcements. Nearby receivers can see the PC’s private IPv4 address, even outside the LAN. The PC advertises a Stream I/O identifier, a version and four IPv4 address bytes. The laptop listens passively. Do not include passwords, keys, certificates or names in the invitation. Radio proximity and recent receipt grant no trust. A recorded announcement can be replayed. This mode still requires the LAN.

**Find PC** starts a search lasting up to six seconds. Require one candidate on the selected network or stop. Only the laptop initiates TCP. Require distinct private addresses on the same subnet and a direct route through the selected adapter. The test fixture accepts only loopback. No background discovery, port scan, automatic retry or manual address fallback.

## Attended code pairing

1. **Authenticate the exchange.** The PC generates a uniform, single-use six-digit secret. The owner enters it on the laptop. Both use it locally as the password for a password-authenticated key exchange (PAKE). Never send the digits, save a password verifier or derive a long-term credential from them. Use distinct SPAKE2 roles and check peer shares before use. Bind the transcript to the protocol version, roles and observed endpoints. Use HKDF-SHA256 with separate labels for directional HMAC-SHA256 key confirmation, ChaCha20-Poly1305 traffic keys and the safety check. Use each expected frame type as authenticated data and a per-direction counter as the nonce. Cap payloads at 16 KiB and abort on malformed, unexpected or replayed messages.
2. **Create identities.** Each device generates a fresh P-256 signing key locally. The laptop sends its public key and proof of possession inside the authenticated exchange. The PC validates the proof and uses a fresh in-memory pair CA to issue seven-day server and client certificates with the respective IP subject alternative names and digital-signature usage. The PC signs the bundle of public root and leaf certificates with its own leaf key. The laptop verifies that signature. Both validate the profile, including the local key match, distinct peer key, chain, time, role and addresses. No private key leaves its device.
3. **Compare and approve.** After the certificate exchange, both sides commit to fresh random values with SHA-256 before revealing them. Each side computes an HMAC over the ordered certificate hashes and both values with the comparison key. Display eight digits and bind the approval messages to the full HMAC. Check both endpoints and all eight digits side by side. Each owner must approve explicitly. Decline any mismatch. A decline or timeout ends the attempt. The eight digits are a human comparison, never a second password to enter.
4. **Save locally.** After both approvals, the laptop installs its profile first. The PC waits for an authenticated receipt before installing its own. Both confirm the result before closing. Subsequent sessions use the same host address and port with a fresh authenticated connection. No automatic stream follows. Approval on one machine cannot prove the other is still paired or online. Installation and failure handling are described below.

**Limits.** The PAKE is intended to resist offline guessing from recorded traffic. An active peer can try a guess against a fresh code or consume the single attempt and deny service. Anyone who sees the code can participate. Stop on unexpected prompts and compare the screens in person. The protocol uses [RustCrypto spake2 0.4.0](https://docs.rs/crate/spake2/0.4.0) with its Ed25519 group. No RFC 9382 interoperability is assumed. The crate reports no independent security audit. Treat the library and this application protocol as requiring cryptographic review before production use.

## Persistence, interruption and revocation

- The [local policy](../../prototypes/lan-video-contract/native-session/src/policy.rs) binds the role, root, local and peer certificates, host IP and port and laptop IP. Keep the profile under the owner-only local NTFS directory `%LOCALAPPDATA%\StreamIO\Pair`. The private key is a separate file. Access control relies on the OS and owner account. Do not share, sync or import the directory. Test roots and fixture credentials never enter a real profile.
- Reject stale approvals under the policy lock. Never overwrite an active pairing. First Run never resumes or imports old drafts or exchange files. Keep those files private. Existing approvals can be reviewed and revoked locally. Require an active policy record, matching profile, latest peer key and matching permit in `pair.lock` on restart and at authorization. Missing, unreadable, malformed or inconsistent state cannot authorize a session.
- The two installs are **not atomic across devices**. An interrupted write or lost receipt can leave incomplete files, one local approval or two approvals despite a reported error. There is no resumable code or remote rollback. Close both attempts, verify each local state and revoke any partial or uncertain pairing before trying again with a fresh code. Stop for local recovery if a profile cannot be verified. Never clear a lock or policy to force access.
- Revoke on each available device. In particular, revoke a missing laptop from the gaming PC. Revocation clears and syncs the local permit before recording the inactive policy. Failed persistence must be reported as a failure. Keep the device offline and verify or retry locally. The lock serializes authorization with revocation so stale workers cannot start new authorized writes once the permit is withdrawn. Bytes already delivered or queued cannot be recalled.
- Changing addresses or replacing an expired or lost device requires new credentials and renewed approval. Keep the peer-key history across rotations. Re-signing a previous peer key must not restore access. Removal of the software does not revoke a pair.

## Session authorization

The laptop initiates a fresh mutually authenticated TLS 1.3 connection. Require app-scoped path, validity, role and key-usage checks, the approved host IP identity and both exact peer pins. Disable resumption, early data and plaintext fallback. Verify current local authorization before application traffic and bind operations to the active session. Check policy again on reconnect. A pin cannot replace certificate validation or proof of private-key possession.

A paired connection alone cannot activate a display, audio or input. Each operation requires its own current scope and owner approval. Reject a request for a different display or capability. Keep capture and media evidence separate from the [no-media session checks](../../prototypes/lan-video-contract/native-session/README.md).

## Verification sequence

Use generated, short-lived test material in a disposable private directory. Do not copy fixture credentials into an installer or the owner's Windows profile. Follow the [First Run checks](../../prototypes/lan-video-contract/native-session/FIRST-RUN.md#engineering-checks) and [no-media checks](../../prototypes/lan-video-contract/native-session/WINDOWS-LAB.md#disposable-verification). The following gates still require evidence.

| Gate | Required evidence |
| --- | --- |
| Discovery | Exercise LAN and opt-in BLE separately. Reject missing or ambiguous invitations and off-subnet peers. Check cancellation, radio denial, address disclosure and cleanup. |
| Code pairing | Exercise both roles and separate approvals. Reject wrong codes, malformed shares, altered or replayed frames, expiry, cancellation and declines. Check interrupted installation, restart, single-use behavior, isolation from obsolete drafts and listener cleanup. |
| Explicit enablement | Empty, incomplete, unconfirmed, malformed, or incompatible state rejects before application traffic. A synthetic owner approves distinct host/client identities. Only that pair can establish TLS 1.3 and exchange a fixed control receipt. No media or arbitrary path. |
| Correct peer and endpoint | Reject missing certificates, same-root alternate leaf/pin, mismatched role/time, wrong host endpoint name/IP, and pin-only acceptance without app-scoped path validation. Confirm there is no resumption, early data, or plaintext fallback. |
| Revocation and restart | Revoke while an owned authenticated fixture session is held; verify that no new application writes start after the revocation observation and that an exact fresh handshake+admission with the revoked credential is denied before application data. Restart from the persistent fixture and deny again. Inject a failed policy write and distinguish local fencing from durable success. |
| Rotation | Confirm a different certificate through the normal owner flow and prove that the new credential works while the revoked old one stays denied. Do not broaden app trust or automatic recovery. |
| Teardown and data minimization | Verify owned listener/session cleanup on stop and failure; retain only outcome, test revision, TLS version and coarse failure class. No codes, check digits, keys, certificate blobs, device addresses, fingerprints, screen data, or real profiles in logs or CI artifacts. |

After those tests pass, qualification of the real pair still requires separate machine authorization, approved private-LAN and display setup, read-only route verification first, and a distinct recording of capture/encode/display evidence. The no-media fixture does not establish Windows GPU or LAN performance.

References: [TLS 1.3](https://www.rfc-editor.org/rfc/rfc8446.html) and [X.509 certificate and CRL profile](https://www.rfc-editor.org/rfc/rfc5280.html).
