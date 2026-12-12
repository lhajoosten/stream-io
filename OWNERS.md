# Stream I/O ownership

This file records project responsibilities. GitHub uses
[CODEOWNERS](.github/CODEOWNERS) on the pull request’s base branch to
request review from @lhajoosten for every path, including the ownership
file itself. Code owners need write access. GitHub waits until a draft is
ready for review and skips the request if the code owner is the author.

A review request does not require approval by itself. Branch protection
and rulesets determine which approvals are required. Independent project
verification remains a separate step.

| Role | Owner | Responsibility |
| --- | --- | --- |
| Project Owner | [Luc Joosten (@lhajoosten)](https://github.com/lhajoosten) | Sets objectives, scope, budget and external permissions. Approves changes to that mandate and retains release and deployment authority. |
| Chief of Staff | The coordinator designated for the current objective | Owns task assignment, concurrent write boundaries, independent verification, escalations and milestone acceptance. Coordinates accepted integration under the repository rules. |
| Task Owner | Named per assignment | Delivers the bounded change and reproduction evidence. Preserves unrelated work and hands off material limitations or blockers. |
| Independent Verifier | Separate from the author for the change being verified | Checks the exact candidate against the agreed criteria and records findings, evidence and unresolved gates. |

Use the relevant issue or pull request for product decisions, dependencies,
and review evidence that belongs in the repository. Route decisions outside
the approved scope, such as access to a new device, a release or a deployment,
through the Project Owner. For suspected vulnerabilities, follow the
[security policy](SECURITY.md). Keep sensitive material out of public issues
and pull requests.

See [AGENTS.md](AGENTS.md), [.agents/operations.md](.agents/operations.md) and
[CONTRIBUTING.md](CONTRIBUTING.md) for the actual operating and integration
procedures.
