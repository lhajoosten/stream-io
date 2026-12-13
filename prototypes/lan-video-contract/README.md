# Loopback-only authenticated stub replay

This contract harness isolates pairing, read-only replay framing and early
delivery from Windows and media codecs. A laptop-role client initiates one
mutually authenticated TLS 1.3 connection, asks for the one approved video
fixture, and receives three **stub access-unit markers**, not H.264. Both
endpoints are hard-coded to IPv4 `127.0.0.1`; the host's listening port and
client's source port are assigned by the OS. There is no production server executable, runtime setting, public bind,
firewall change, input channel, device call, or external network use.

The Rust harness generates a fresh CA, host, enrolled laptop and unenrolled
laptop for the suite using rcgen. The TLS configuration verifies the chain, role
and host loopback IP SAN with rustls. The peers check the exact enrolled
certificate SHA-256 pin before any application message. Rust keeps the
disposable keys in memory and passes each separate-process worker its own
identity over a private pipe.

## Run

From the repository root, use Rust 1.100.1 and a native C toolchain for
the ring cryptographic provider. Fetch the locked dependencies for the
runner before using Cargo in frozen mode.

```sh
export RUSTUP_TOOLCHAIN=1.100.1
rustup toolchain install "$RUSTUP_TOOLCHAIN" --profile minimal
cargo fetch --locked --manifest-path prototypes/lan-video-contract/rust/Cargo.toml \
  --target "$(rustc -vV | sed -n 's/^host: //p')"
cargo test --frozen --manifest-path prototypes/lan-video-contract/rust/Cargo.toml
```

The Python baseline remains available for the existing workflow and native
test helper callers. It uses Python 3.10+ with TLS 1.3 and the [native test
certificate generator](../../crates/session/tests/certificates.rs).

```sh
cargo fetch --locked --manifest-path crates/session/Cargo.toml \
  --target "$(rustc -vV | sed -n 's/^host: //p')"
python3 -B prototypes/lan-video-contract/test_replay_contract.py
python3 -B prototypes/lan-video-contract/test_enrollment_policy.py
```

The positive test pauses the sender after its first unit, and confirms the
first identity/PTS/payload-verified marker reaches the stub sink before the
sender attempts protocol END or finishes. It then releases the sender and
checks the entire ordered fixture. This is a delivery assertion, not
decoded frames, a latency measurement or desktop playback.

Negative tests reject missing client certificates, a same-CA but
unenrolled client, a host pin mismatch, unauthorized requests, corrupt or
out-of-order units, duplicate IDs, oversized/truncated messages, early END
and an idle peer. A length-over-limit header is rejected before receiving
its body. After the one read-only subscription, the sender accepts no
further client messages or operations.

## Laptop-initiated clean transport close

The always-on close/reconnect check accepts one read-only subscription,
sends no media, and waits for the laptop role to initiate TLS close. Both
socket owners must complete close-notify and release their sockets before a
fresh, non-resumed TLS 1.3 connection on the same host listener. The second
connection independently authenticates both peers and repeats the subscription.
A separate regression rejects abrupt TCP EOF as evidence of graceful TLS
shutdown. This is a loopback transport lifecycle check, not interruption of a
running receiver, media teardown, UI integration, or a reconnect timing claim.

## Bounded contract

Messages use an unsigned type byte and network-order 32-bit length, capped
at 1,024 bytes. The fixed subscription must match byte-for-byte; each unit
marker contains a 16-bit ID, 64-bit 100 ns nominal PTS, and a nonempty
payload. The client already owns the ordered ID/PTS/payload-digest table;
it never learns trust from the sender. Only a verified marker reaches the
stub sink. END must be empty and follow all three markers. One monotonic
deadline bounds replay reads, not just individual socket reads.

## Optional pinned H.264 media check

Generate and verify the **default** 1080p60 pair using the
[offline fixture recipe](../windows-video/fixture-gen/README.md#build-generate-and-verify).
Use the same FFmpeg executable on PATH and check the bundle's exact hashes
with the [native target runbook](../../docs/research/004-native-decoder-target-check.md#1-prepare-and-verify-the-input).
On Linux, use the same shell and run the 1080p60 cases from the repository
root. This includes the separate-process check.

```sh
STREAM_IO_TEST_SYNTHETIC_60_DIR="$build/first" \
  cargo test --frozen --manifest-path prototypes/lan-video-contract/rust/Cargo.toml \
    opt_1080p60_ -- --ignored
```

The whole-fixture check uses a separate synthetic subscription and the same
enrolled IPv4 loopback TLS and 1,024-byte framing. It collects exactly
21,243 bytes and verifies the local SHA-256 pin before starting a bounded
FFmpeg software decode. The host waits on a test synchronization gate
before it attempts transport END. The receiver supplies all verified
bytes then closes FFmpeg stdin, verifies 60 decoded outputs with FFmpeg
progress, checks the host has not attempted END, and only then releases
the host. The short and wrong-byte tests verify neither input reaches the
decode callback. Default runs do not need FFmpeg or fixture files and skip
the five optional positive media cases.

This proves whole-fixture software decode before **transport END**, not
incremental decode or output before decoder stdin EOF. There is no
production media protocol, native Windows decode, GPU, LAN, presentation,
or latency evidence.

## Separate decoder stdin boundary check

The same opt-in command also runs a Linux pipe experiment. It first
derives a full-input 60-frame SHA-256 reference with software FFmpeg.
In a separate loopback exchange it verifies the complete pinned fixture
before handing any bytes to another software decoder. The pipe pump
holds back at least half the verified fixture until one complete decoded
frame hash from FFmpeg matches the offline reference, with decoder stdin
still open. Then it feeds all remaining bytes, closes stdin and requires
all 60 ordered hashes to match. One deadline bounds the incremental pump
and completion, with child termination on failure. The probe limits and
output flushing are explicit; the test does not retry if early output
is missing. Tested with FFmpeg 7.1.5 on Linux.

This check deliberately does not hold transport END; that is the
separate test above. The full fixture is already in memory when the pipe
experiment starts. This is not incremental transport, a claim about
Media Foundation EOS/drain, or native hardware evidence.

## Combined decoder and transport boundary check

The same opt-in command also runs a distinct staged replay. The host
sends only the first half of the pinned synthetic H.264 bytes and waits
before sending either the rest or transport END. The receiver checks the
prefix SHA-256 against its independently verified local fixture before
starting FFmpeg. One matching decoded frame hash with decoder stdin open
unlocks the host. The receiver then checks the whole fixture size and
SHA-256 plus empty transport END before feeding any tail to FFmpeg.
All 60 software frame hashes must match the offline reference.

The host and receiver use an in-process test event for the gate, not a
new wire acknowledgement. Corrupt or short prefixes neither invoke the
decoder callback nor release the sender; short or corrupt tails are
rejected before delivery to the callback. This verifies early output for
the fixed pinned fixtures and tested boundary, not a production streaming
protocol, codec latency, native Windows decode, hardware, real LAN,
presentation or input.

### Opt-in 1440p60 staged check

Generate and verify the separate QHD fixture using the
[1440p60 software profile recipe](../windows-video/fixture-gen/README.md#optional-1440p60-software-profile).
In the same shell from the repository root:

```sh
STREAM_IO_TEST_SYNTHETIC_1440P60_DIR="$build/qhd-first" \
  cargo test --frozen --manifest-path prototypes/lan-video-contract/rust/Cargo.toml \
    opt_1440p60_ -- --ignored
```

Set both fixture-directory variables and use the filter `opt_` to run all
optional Rust cases. Use the same variables with the Python baseline command
to run its matching cases. QHD uses
the same staged proof with a distinct subscription and an exact
42,738-byte `synthetic-1440p60.h264` SHA-256 pin
`eeb04817eb98fcf91474746f2c96630a06c83723ad6e59cbde9d97f85f3b2371`.
The receiver derives its trusted prefix from the locally verified pair's
H.264 file, not metadata from the peer. Neither subscription accepts the
other profile. QHD input is an upscaled synthetic pattern, not a Windows
or RTX 4080 capture; the test does not qualify QHD on native hardware.

## Separate-process 1080p60 check (Linux)

With the verified **default** 1080p60 fixture, start the supervisor:

```sh
cargo run --frozen --manifest-path prototypes/lan-video-contract/rust/Cargo.toml \
  --bin run-staged-processes -- --fixture-dir "$build/first"
```

The supervisor checks the fixture pin before starting a sender and a
receiver in separate child processes on Linux with `/proc` mounted.
Each run creates fresh test certificates and passes a private identity to
each child through its stdin pipe. The receiver initiates
the enrolled TLS 1.3 connection on IPv4 loopback; the staged framing
and byte pins are the same as above. Only a local parent/child pipe
signals the sender to release its verified tail and END, not a wire
operation. The compact JSON receipt records distinct worker IDs, the
fixture and first-frame SHA-256, and the final count of matching hashes.
A deadline bounds worker execution; on failure the supervisor stops its
own worker process groups and reaps its direct children. Test keys are
not retained. This is not a two-device test, native decode, or latency
measurement.

## Limits

This does not replace the software FFmpeg loopback experiment or prove
anything on the Windows host/laptop. The native pre-EOS fixture mode in
[#28](https://github.com/lhajoosten/stream-io/pull/28) authenticates the
entire startup fixture and requires stdin EOF before Media Foundation;
the definitions of stdin EOF, protocol END and Media Foundation EOS/drain
are deliberately separate. Using a real private LAN, pairing actual
devices, native incremental decode, presentation and granting input
permissions would be separate authorized steps.
