# Engineering and evidence gates

Apply these as review gates to affected behavior. Record applicable checks and evidence in the task's verification receipt. A failing applicable gate must be remediated before acceptance.

- **Rust ownership.** Let ownership express data and resource lifetimes. Prefer standard Rust idioms, explicit errors and simple data flow. Format and lint affected Rust through the repo's normal commands once a codebase exists. Use focused tests for changed behavior and previously failing paths.
- **Unsafe and FFI.** Keep unsafe blocks small at audited boundaries. Document concrete safety invariants and how callers satisfy them, including ABI, pointer validity, lifetimes, reference and thread constraints, and ownership transfer. Validate external inputs. Contain unwinding at foreign boundaries. Test error paths and resource cleanup. Use types and RAII wrappers where they enforce actual invariants.
- **Resources and concurrency.** Assign ownership for GPU surfaces, COM objects, handles, sockets, threads and timers. Test initialization failure, cancellation, device loss, disconnect and repeated teardown for affected paths. Bound queues and buffers, record backpressure and drop policies, and make lock ordering and shutdown behavior explicit. Test relevant saturation, ordering and concurrency failure modes.
- **Security.** Require authentication and authorization for media, control and input. Bind access to the paired device and current session. Use maintained cryptographic protocols and libraries. Validate peer messages and limit resource use. Review secret handling, replay protection, revocation and operation across reconnect. Verify rejection of unauthorized use on owned devices and keep credentials and sensitive session data out of logs.
- **Dependencies and design.** Justify additions by requirement, compatibility, license, security and maintenance cost. Pin application dependency resolution once a build exists and record reproducible toolchains. Prefer existing abstractions and the smallest coherent change. Introduce an abstraction when it reduces coupling or enforces a demonstrated invariant.
- **Windows integration.** Exercise actual host/client entry points on Windows for changes touching capture, graphics, encoding, decoding, audio, input, session or recovery. Document OS/driver versions and hardware used. Use mocks to cover controlled failures and native runs to establish real API and device behavior.
- **Performance.** Measure before optimizing. Profile affected data paths, document workloads and latency boundaries, and capture queue, drop, resource and error counters relevant to the hypothesis. Archive exact run configuration, scripts or procedure and raw or appropriately redacted output. Compare equivalent conditions to the baseline and investigate regressions. Reserve production-readiness and performance claims for criteria supported by recorded reproducible evidence.

## Evidence labels

| Label | Required provenance |
| --- | --- |
| Simulated | Named synthetic workload or model, assumptions and observed outputs |
| Mocked | Test command, replaced dependencies and assertions |
| Locally verified | Actual entry point, revision, commands and observed results on the named environment |
| Hardware-verified | Actual target devices and APIs, full configuration, observed results and reproduction recipe |
| Independently reviewed | Distinct verifier, exact candidate, checks independently run and explicit disposition per criterion |

Independence is recorded in addition to the evidence source. A corroborated mocked result remains mocked. Keep evidence gaps explicit. Preserve verified findings, architecture decisions, and benchmark methodology and results under `docs/` with links or a durable reproduction recipe.
