# Manual physical-test handoff

This records the minimum owner-operated handoff for [Stream I/O #94](https://github.com/lhajoosten/stream-io/issues/94)
and [Switchboard #66](https://github.com/lhajoosten/switchboard/issues/66).
It works with an ordinary issue or pull request link and a short result
attached by the owner. It is not a shipped Switchboard feature, shared
backend, new transport, or approval mechanism. Either product remains
usable by itself.

## One handoff, one approved operation

1. **Prepare the request.** Attach the exact PR and commit, one action from
   the table below, the required prerequisites, and which result is
   needed. A Switchboard “Needs you” task can point to it; it cannot start
   Stream I/O or act on the target.
2. **Get the scope from the owner.** The owner separately approves the
   intended machines, operation, and test output. Approval to inspect
   metadata does not grant capture, encoder, audio, input, connection,
   installer, or deployment permission. If the approval is absent,
   stale, or ambiguous, do nothing on either machine.
3. **Run it manually.** The owner opens Stream I/O and performs only
   the approved runbook action. Stop and record a failure if the intended
   adapter/output or other prerequisites do not match. Do not retry on a
   different display, device, or network without new approval.
4. **Return a small result.** Attach the sanitized outcome back to the
   task or PR. No agent starts a stream, gains screen or remote-input
   access, or collects a log directly from the target.

| Requested action | Start here | What its result means |
| --- | --- | --- |
| Read-only Windows inventory and display routing | [Windows feasibility preflight](../research/002-windows-feasibility-preflight.md), then the [metadata-only host routing check](../../prototypes/windows-dxgi-capture/README.md#metadata-only-nvidia-host-routing-check) | Confirms or rejects the intended adapter/output route. Does not open Desktop Duplication or establish actual capture, encode, or display. |
| Approved laptop-only synthetic decoder check | [Native decoder target check](../research/004-native-decoder-target-check.md) | Reports the fixed local fixture/software-versus-hardware observations on that target. Does not establish host capture, LAN or end-to-end latency. |
| Approved synthetic LAN setup test | [Owner setup test](../../prototypes/lan-video-contract/setup-test/README.md) | Checks one paired transfer, native decode and distinct GDI paints. Record diagnostic timing and visible behavior separately. Leaves host capture, encoding, hardware acceleration and physical latency unverified. |
| Separately authorized physical LAN playback | [Playable LAN acceptance](../spec/001-playable-lan.md), then [measurement protocol](../measurement/001-capture-to-presentation.md) | Requires both intended Windows devices, explicit capture/encoder approval, paired transport and actual measurements. Report 1080p60 and 1440p60 as separate observations; a missing prerequisite is not a lower-resolution fallback pass. |

A private fixed-clip playback build or a hosted/synthetic CI receipt
can be attached as background evidence. It does not replace any of
these owner-operated target checks. Neither a closed issue nor a
completed Switchboard task is evidence that hardware was exercised.

## Pasteable result

```text
Exact PR / commit:
Action: read-only metadata | laptop synthetic decoder | synthetic LAN setup | physical LAN playback
Approved scope: confirmed for this action | absent / unclear
Environment: intended physical targets | hosted Windows | synthetic / offline
Status: PASS | FAIL | NOT RUN
Observed:
Not exercised:
Next owner decision, if needed:
```

Record **PASS** only when the exact authorized action ran and passed its
criteria. Use **FAIL** if an exercised criterion failed. Use **NOT RUN**
for missing authorization, tools, prerequisites, or a referenced check
that was never attempted. For example, a hosted 1440p loopback does not
convert physical 1440p playback to PASS.

Use role names such as “intended desktop” and “intended laptop”. Keep
IP addresses, certificates/fingerprints, tokens, private paths, display
serials, screenshots, pixels, audio, logs with personal data, and any
unneeded device identifiers out of the handoff. If richer evidence is
needed, ask the owner where to keep it before sharing; do not attach it
automatically. Never embed credentials or instructions that turn the
task into a runnable remote command.
