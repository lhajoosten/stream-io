# Owner-approved LAN device enrollment and revocation

**Status:** Design only. This specifies a no-media software gate for [live 1080p60](https://github.com/lhajoosten/stream-io/issues/78). It does not configure listeners, enroll real devices, change trust, run on the owner's machines, or qualify LAN streaming.

## Starting point and boundary

The [authenticated loopback fixture](../../prototypes/lan-video-contract/README.md) already combines TLS 1.3, role-specific certificate trust, a client endpoint identity check, and exact peer certificate pins. Its fixture certificates are generated for a test, not enrolled by an owner and not suitable for distribution. Keep the same authentication layers for the first product candidate; do not make a pin a substitute for certificate validity or proof of private-key possession. The laptop initiates the connection. The Windows host decides whether any media may leave the machine.

No cloud identity provider, SSH/RDP, public listener, automatic port forwarding, discovery, plaintext fallback, default certificate, or trust-on-first-use. Initial scope is one approved device pair on a private IPv4 LAN. Treat other clients on that LAN as untrusted. Network isolation complements but does not replace authentication. This design does not select a Windows certificate-storage implementation or a polished pairing UI.

## Enrollment and connection

1. **Identify the devices locally.** On each device, an owner explicitly creates or selects its dedicated Stream I/O credential with the appropriate server/client role. Private keys remain on the device. Share only a deliberately exported public certificate and its SHA-256 DER fingerprint through an owner-controlled local channel. A host endpoint is a separate approved value; it is not an implicit authorization to trust the certificate received from that address.
2. **Confirm on both sides.** While physically present or via a separately authenticated channel, compare the **entire** fingerprint with the value displayed by the intended peer. On the host, approve that laptop certificate and client role. On the laptop, approve the host certificate and the exact local endpoint identity the certificate covers. An IPv4 literal must match an IP subject alternative name; no wildcard, hostname-verification disable switch, or LAN-wide trust. A changed host address needs a fresh identity check and explicit update if the certificate no longer covers it.
3. **Persist a local policy.** Store the active peer certificate/pin, role, applicable endpoint identity, and local enrollment state in app-private storage restricted to the owner. Never install test roots into the OS trust store. Keep private-key material outside the peer store. A missing, unreadable, malformed, or incompatible policy leaves streaming disabled; there is no fallback. A replacement starts as a new explicit enrollment and never silently resurrects a revoked record. Treat approved test certificates and fixture roots as separate from live enrollment.
4. **Authenticate before use.** For every new session, require a full, mutually authenticated TLS 1.3 handshake with certificate path, time and role/key-usage checks using only app-scoped trust. Verify the approved host endpoint identity on the laptop, and the exact enrolled pin on both sides. Before any application greeting/media, check the current non-revoked authorization and session scope. Keep TLS resumption and early data disabled for this first gate; reconnect must not inherit stale approval. Stop on mismatch without automatic downgrade or enrollment.
5. **Authorize capture separately.** Pairing grants no capture or input by itself. To participate in the first physical test, the owner explicitly enables the approved temporary view-only capture on the selected host/display. No capture starts merely because a peer reconnects. A client cannot request a different display, activate audio or send input under this authorization. The live test and its measurement criteria remain in the [Playable LAN spec](001-playable-lan.md).

## Revocation semantics

- Revocation is an explicit local action. The side applying it disables new admissions for that peer immediately and invalidates any active session for the same enrollment before returning success. A stale authorization in a worker may not win a race against revocation: admissions and frame sends must refer to the current enrollment generation. Stop admitting/sending new application media after the local revocation takes effect; bytes already delivered or queued before that point cannot be recalled.
- Persist the revoked state atomically. If the persistent update fails, keep the application session fenced, report a local failure, and do not claim durable revocation. A restarted process uses only a valid committed policy, not transient success state. A future implementation needs a defined recovery path for write failure before claiming restart-safe revocation. Removing the host on the client disconnects and disables that endpoint on that client; loss of a laptop is handled from the host, not by requiring access to the lost laptop.
- Replacement/re-enrollment requires the same explicit owner flow and a distinct new credential. Revocation does not alter Windows trust stores, other enrolled peers, or firewall configuration. Expose status without peer identifiers, secrets, or fingerprints in diagnostic exports.

## Verification sequence

Use generated, short-lived test material in a disposable private directory. Do not copy fixture credentials into an installer or the owner's Windows profile. Repeat the existing no-media TLS lifecycle checks unchanged while adding a separate enrollment-policy fixture.

| Gate | Required evidence |
| --- | --- |
| Explicit enablement | Empty, incomplete, unconfirmed, malformed, or incompatible state rejects before application traffic. A synthetic owner approves distinct host/client identities. Only that pair can establish TLS 1.3 and exchange a fixed control receipt. No media or arbitrary path. |
| Correct peer and endpoint | Reject missing certificates, same-root alternate leaf/pin, mismatched role/time, wrong host endpoint name/IP, and pin-only acceptance without app-scoped path validation. Confirm there is no resumption, early data, or plaintext fallback. |
| Revocation and restart | Revoke while an owned authenticated fixture session is held; verify that no new application writes start after the revocation observation and that an exact fresh handshake+admission with the revoked credential is denied before application data. Restart from the persistent fixture and deny again. Inject a failed policy write and distinguish local fencing from durable success. |
| Rotation | Confirm a different certificate through the normal owner flow and prove that the new credential works while the revoked old one stays denied. Do not broaden app trust or automatic recovery. |
| Teardown and data minimization | Verify owned listener/session cleanup on stop and failure; retain only outcome, test revision, TLS version and coarse failure class. No keys, certificate blobs, device addresses, fingerprints, screen data, or real profiles in logs or CI artifacts. |

After those tests pass, qualification of the real pair still requires separate machine authorization, approved private-LAN and display setup, read-only route verification first, and a distinct recording of capture/encode/display evidence. The no-media fixture does not establish Windows GPU or LAN performance.

References: [TLS 1.3](https://www.rfc-editor.org/rfc/rfc8446.html) and [X.509 certificate and CRL profile](https://www.rfc-editor.org/rfc/rfc5280.html).
