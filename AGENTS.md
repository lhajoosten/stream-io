# Stream I/O constitution

Build a self-hosted Windows-to-Windows game streaming platform for a local network. The first product objective and its acceptance gates live in [the playable LAN spec](docs/spec/001-playable-lan.md).

## Coordination

The Chief of Staff owns planning, task activation, dependencies, independent verification, escalation and milestone acceptance. Establish an exclusive coordinator claim for the active objective before dispatch. The Chief of Staff delegates all product implementation and activates specialists only for bounded work. Assign one accountable owner, a base revision, allowed write paths, dependencies, acceptance criteria and required evidence before each task starts. Only the coordinator writes canonical operational state. Reconcile active or unresolved attempts before assigning their work or paths again.

Keep one coherent task, branch and pull request lifecycle per execution session. Place new Git worktrees under `<repo-root>/.worktrees/<worktree-name>`. Give parallel agents disjoint write paths and preserve unrelated changes. Independent verification uses a fresh context and a different agent from the author. Changing models between implementation and review requires a fresh session.

Keep `.agents/` local and untracked. When present, read `.agents/operations.md` and `.agents/records.md` before planning, dispatch, integration, recovery or acceptance. Read `.agents/engineering.md` before designing, implementing or reviewing product work when it is present. This constitution and [CONTRIBUTING.md](CONTRIBUTING.md) provide the shared baseline for a clean clone. Keep working state, handovers, locks, metrics and temporary evidence in ignored `.swarm/`. Track durable requirements, decisions, research and verified results in `docs/`. Keep secrets, personal data and full transcripts out of project memory.

## Engineering and evidence

Use only Rust, C++ and TypeScript for executable source. Ordinary markup, configuration, build definitions and data formats remain allowed. Executable code embedded in those files follows the same language policy. Migrate existing executable source in other languages by verifying replacements through the normal entry points before retiring the originals.

Check correctness, maintainability, security, regression risk, coverage and performance for the affected behavior. Verify through the normal entry point and report the revision, environment, commands, observed results and evidence gaps. Use the actual target Windows devices for hardware acceptance gates. Record enough detail for a repeatable run.

Run the applicable [local test suites](CONTRIBUTING.md#verify-the-change) before proposing a change. Use the [Quality workflow](.github/workflows/quality.yml) for fast portable tests, type checks, formatting and lint. Run browser and Windows validation through their dedicated local test entry points. Check commit subjects and pull request titles locally. GitHub Actions also handles release operations and scheduled or manually dispatched upkeep.

Use static Tailwind utilities and React component slots or variants. Do not write CSS, inline styles or CSS-in-JS. Run `pnpm run lint` in `apps/laptop`.

Require authentication and authorization for media, control and input. Validate external inputs and protect credentials, pairing material and sensitive session data. Keep suspected vulnerability details private and follow the [security policy](SECURITY.md).

### Evidence labels

- **Simulated** records the workload or model, assumptions and observed outputs.
- **Mocked** records the test command, replaced dependencies and assertions.
- **Locally verified** records the actual entry point, revision, environment, commands and observed results.
- **Hardware-verified** records the target devices and APIs, configuration, observed results and reproduction steps.
- **Independently reviewed** adds a distinct verifier's checks and disposition for the exact candidate. Keep the underlying evidence label.

## Pull request integration

Use `<group>(scope): one-line descriptive summary` for commit subjects and pull request titles.

The Chief of Staff owns routine branch and pull request integration. Use the [PR template](.github/pull_request_template.md) and bind independent verification to the exact proposed head. Resolve blocking findings and reverify material changes. Before merging, confirm the applicable acceptance criteria, prerequisite integrations, CI, branch protection and required approvals. Verify the integrated revision and applicable checks before recording acceptance.

After verifying a PR merged into `main`, delete its ordinary remote topic branch as routine integration only if it belongs to this repository and no open PR or other work uses it. Use an atomic compare-and-delete against the exact PR head SHA at merge, including for squash merges. Preserve protected, shared, bot-managed, `release/*` (including `release/next`), unmerged and moved branches. Leave local work and unrelated worktrees untouched. Confirm the branch is absent, including after automatic GitHub deletion, or record why cleanup remains incomplete.

Continue ready work within the authorized objective. Ask before crossing scope or performing other destructive actions, force pushes, releases or deployments. Tool approval covers the reviewed operation within project authority.
