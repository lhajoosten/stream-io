# Operational records

Markdown is the record format. Headings below define required fields. Use stable IDs (e.g. `M01`, `T001`, `T001-A01`), UTC timestamps and repository-relative artifact paths. Use `none` for inapplicable fields and `unknown` for unavailable observations. Include a Git SHA where one exists. On an unborn branch or for an uncommitted candidate, record the base or its absence and a content hash of the candidate or exact evidence bundle. Record the command used to generate or check that identity.

Create directories when used. Only the lock holder writes state and task records. Each worker writes only its own attempt receipt and assigned outputs. Publish complete files using a temporary sibling and same-filesystem rename. Avoid partial updates to multiple records by publishing the task first, then updating the state summary. Task records are authoritative for task status. If a summary lags, rebuild it from task records and artifacts. If two records disagree on assignments, freeze the affected writes pending reconciliation.

## Checkpoint · `.swarm/state.md`

- Objective spec and authorization reference, current phase and next action.
- Coordinator alias, generation, timestamp and checkout. Record current branch, base/integrated revision, PR if any and runtime surface.
- Milestones with ID, outcome, dependencies, gate criteria, required evidence level, status, acceptance reference or blocker.
- Budget, active attempts, pending decisions and external prerequisites.
- Last reconciliation and recovery outcome. Point to open records and state whether any work needs to be fenced.

## Task · `.swarm/tasks/<task-id>.md`

- ID, milestone, accountable role, bound owner or pending binding, and reviewer task ID where applicable.
- Deliverable, in-scope paths and actions, out-of-scope work, task dependencies and required external resources.
- Criterion IDs with observable outcomes, verification commands or methods and required evidence level.
- Checkout, branch, expected base, reserved paths or other resources, runtime handle and attempt number.
- Budget, created/started/updated UTC, status, next step and blocker.
- Attempt history, receipts, candidate and verifier references. Record exact candidate and evidence scope on acceptance.

Status transitions are `queued` → `active` → `ready for verification` → `accepted`. Use `blocked` or `cancelled` when appropriate and preserve the reason. A failed gate returns the producer to `queued` for a new attempt or `blocked` if a prerequisite is missing. Verification tasks finish when their result is recorded and the Chief of Staff checks its provenance and completeness. A completed verification task can report a failed producer criterion and requires no recursive review task.

For integration work, record branch, base and PR URL, current PR head SHA, independent verification reference, required checks and rules, open findings and dependency PRs. Record PR opened, under review, remediation required, independently verified, merge authorized, merged and integration verified as applicable. Include the landing SHA, branch verification and unresolved risks. These events accompany the existing task states. Product acceptance still requires its specified evidence, including native and hardware evidence where applicable.

## Attempt receipt · `.swarm/attempts/<task-id>/<attempt-id>/receipt.md`

- Task and attempt IDs, agent alias, role, start/end UTC, result and candidate identity.
- Changed files, artifact paths, exact commands and inputs, environment, outcomes and evidence level per criterion.
- Open findings, blocked or unverified criteria, reproduction steps and next bounded action. Record whether all writers and processes have stopped.
- Active execution minutes, token usage if exposed, and coordination minutes. Include rework reason, regression and governance events if any, plus optional handover observations.

For a verification receipt, also record the producer attempt and candidate, reviewer independence, independently run checks per criterion, findings and pass/fail/unverified disposition with evidence links. Keep raw logs, traces and files under the attempt directory until the coordinator promotes durable results to `docs/`. A shared link or paste into the authorized parent session may deliver a receipt when an agent lacks writes. The coordinator persists it and records provenance.

## Measurement · `.swarm/metrics.tsv`

Use an append-only event table written by the coordinator. Header columns are `utc`, `event`, `milestone`, `task`, `attempt`, `minutes`, `tokens`, `reference`. Use one row per attempt summary or discrete event, with a pointer to the record. Use `unknown` for missing measurements and avoid free-text sensitive details. Relevant event values are `execution`, `coordination`, `human_intervention`, `first_verification_pass`, `first_verification_fail`, `first_verification_unverified`, `rework`, `regression`, `governance_violation`, `accepted`, `cancelled`, `recovery_success`, `recovery_incomplete`, `conflicting_work` and `milestone_accepted`.

At milestone review, derive task completion from accepted tasks over created tasks, with cancelled and still-open counts. Report first-pass verification by disposition over first verifications, and count rework, regressions, violations, human interventions and conflicting or duplicate assignments from events. Count each human decision or action needed to progress once. Sum execution and coordination time separately. For tokens per accepted task, sum known producer, rework and verification usage attributable to that task and show coverage and the number of tasks with incomplete usage. Describe milestone delivery using acceptance dates and outstanding gates. Recovery succeeds when a fresh context restores authoritative state and identifies a safe next action without asking the owner to reconstruct history. Track incomplete recoveries and time to reconcile. Collect metrics at existing transitions. Distinguish missing data from zero.
