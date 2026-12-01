# Bootstrap report

## Outcome

The repository has a constitution, a Chief of Staff operating protocol, a task and evidence record contract, engineering gates and a playable LAN specification. The Chief of Staff delegates product work and controls milestone acceptance. Specialists and independent verifiers activate on demand. A local Git baseline preserves the governance. The first planning assignments begin in a fresh Chief of Staff session.

The install occurred in the Stream I/O project root on `main`. The branch was unborn during the delegation exercises, so synthetic candidates used content hashes. The bootstrap created governance and disposable operational evidence only. [Constitution](../../AGENTS.md) · [Operations](../../.agents/operations.md) · [Records](../../.agents/records.md) · [Engineering gates](../../.agents/engineering.md)

## Validation

| Check | Observed result |
| --- | --- |
| Governance consistency | Checked the task and verification dependency rules, ownership, status authority and evidence gates together. Independently checked that the live checkpoint and handover agree on where product authority begins. Checked relative Markdown links and Git whitespace. Git confirmed the operational state and worktree directories are ignored. |
| Native delegation | Started a bounded worker without inherited conversation. It read the assignment, wrote an exact-byte synthetic candidate and published an atomic receipt in its assigned attempt directory. The native message named the receipt and confirmed the worker had stopped. The runtime listed the worker as completed. |
| Independent verification and recovery | A different worker started without inherited conversation. Using the repository and fixture, it reconstructed the live startup state and reconciled a stale summary against the canonical task and receipt. Its `cmp`, `od` and `sha256sum` checks independently validated the 16-byte candidate and digest `1c8addeb492cd299789dfc55554f965ef914d167d05d28f730784720bc934f12`. It identified quarantine as the safe action if the receipt and liveness were missing. The coordinator accepted the fixture and refreshed its summary. |
| Coordinator contention | Two concurrent `mkdir` attempts yielded one successful claim. A second generation could claim after the first released. This exercised the local cooperative lock. Cross-machine fencing remains an authorization and recovery responsibility. |
| Initial objective | The spec defines the target Windows devices, integrated acceptance gates and the proof required for 1080p60, hardware acceleration, p95 video latency, audio, input, session security and a 60-minute run. The handover provides the first planning assignments and directs the Chief of Staff to turn the objective into a milestone dependency graph. |

Local exercise receipts are under ignored `.swarm/bootstrap-smoke/.swarm/attempts/`. This is synthetic organizational evidence. Product and target-hardware results begin with the first objective. [Playable LAN specification](../spec/001-playable-lan.md)

## Runtime limits and startup

Native collaboration was exercised in the bootstrap session with a shared workspace and isolated conversation contexts. Use explicit write ownership on that surface. The installed Codex CLI reported version 0.172.0 and exposed session and structured-output options in help. A local prompt discovery probe, `codex debug prompt-input`, stopped at a read-only filesystem error. The standalone CLI fallback remains unverified here. The handover starts by checking the fresh session's capabilities and supports recovery from disk without prior conversation.

The bootstrap used scoped approval for the protected governance path and local Git metadata. A future session must confirm its own write permissions. Confirm target Windows access, OS and drivers, client hardware decoding and LAN topology during feasibility. Runtime continuation depends on an active authorized session or an authorized external launcher. [Runtime notes](../../.agents/operations.md#runtime-selection) · [Fresh Chief of Staff prompt](handover.md)
