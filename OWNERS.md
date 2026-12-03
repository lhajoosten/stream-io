# Stream I/O ownership

This file records project responsibilities. It is not a GitHub
`CODEOWNERS` file, does not assign repository permissions, and does not
replace branch protection or required approvals.

| Role | Owner | Responsibility |
| --- | --- | --- |
| Project Owner | [Luc Joosten (@lhajoosten)](https://github.com/lhajoosten) | Sets objectives, scope, budget and external permissions. Approves changes to that mandate and retains release and deployment authority. |
| Chief of Staff | The coordinator designated for the current objective | Owns task assignment, concurrent write boundaries, independent verification, escalations and milestone acceptance. Coordinates accepted integration under the repository rules. |
| Task Owner | Named per assignment | Delivers the bounded change and reproduction evidence. Preserves unrelated work and hands off material limitations or blockers. |
| Independent Verifier | Separate from the author for the change being verified | Checks the exact candidate against the agreed criteria and records findings, evidence and unresolved gates. |

Use the relevant issue or pull request for product decisions, dependencies,
and review evidence that belongs in the repository. Route decisions outside
the approved scope, such as access to a new device, a release or a deployment,
through the Project Owner. Do not post credentials, raw captures or other
sensitive material into an issue or pull request.

See [AGENTS.md](AGENTS.md), [.agents/operations.md](.agents/operations.md) and
[CONTRIBUTING.md](CONTRIBUTING.md) for the actual operating and integration
procedures.
