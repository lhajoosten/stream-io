# Synthetic setup transport

Use the [setup launcher and owner checklist](../../prototypes/lan-video-contract/setup-test/README.md) for a Windows trial. First follow [Windows lab enrollment](WINDOWS-LAB.md) on the two authorized devices. Keep the approved private route and firewall scope. Use trusted local files and process handles throughout, with no shares or path redirection. The enrolled profiles and private keys stay on their respective devices. This command never enrolls, changes policy or accepts an address.

Build from this directory with the Windows lab toolchain and the locked dependencies already fetched.

```powershell
cargo build --frozen --release --features setup-test --bin stream-io-setup-test --target x86_64-pc-windows-msvc
```

The host command is `stream-io-setup-test.exe host <bundle-dir>`. The launcher starts `stream-io-setup-test.exe laptop <bundle-dir>` with stdout connected directly to the decoder's binary stdin. Use the same [generated fixture](../../prototypes/windows-video/fixture-gen/README.md) on both devices. Never pipe through a text shell. The setup executable checks for a pipe, but the owner must trust the launcher and receiver. Keep stderr separate. Both endpoints require local confirmation on each run. Declining exits with an error before opening a listener or connection. The host listens for up to 60 seconds after confirmation and accepts one connection. A new run requires a fresh confirmation and full handshake.

## Transfer limits

- Each endpoint requires the exact 1,926-byte CSV (SHA-256 `d3438b28895849976e046f82c4798d1d40931562b10a3bc22637061299d40419`) and 21,243-byte H.264 file (`b554078b735527a66890672ec2c45586e2554646051d1698ccd8945099d7864a`). The generator output can differ across FFmpeg builds. Do not change the pins to accommodate a mismatch.
- Both ends use full TLS 1.3, the enrolled certificate pins and private endpoints. Opening record `V610` and a fresh random session ID separate this path from `OPEN` and `V601`. The client requests one access unit at a time. Both sides check current pair authorization for each exchange. The client verifies the entire response header against the session, sequence, timestamp and expected length before reading into a fixed 4,096-byte buffer. The bytes must match the pinned picture.
- Laptop stdout begins only after authenticated admission. The receiver gets `SIOVID01`, the local CSV and local clip as references, then 600 records. Each record is `AU01`, a 32-bit ID from 1 through 600, 64-bit synthetic PTS in 100 ns units, 32-bit payload size and the verified **received** payload. Integers are unsigned and big-endian. PTS is `floor((id - 1) * 10000000 / 60)`. The host cycles the 60 pictures ten times. The final `SIOEND01` and EOF require a successful authenticated close. Require both the full marker and a successful process exit.
- Scheduling allows 100 ms of nominal lead. Backpressure blocks the next request. There is no application queue, retry or resynchronization. Socket operations and individual pipe deliveries have five-second limits. A watchdog enforces a 30-second transfer cap including close and ends the single-use process if local I/O stalls. A slow decoder startup can therefore fail the trial. A stop or revocation cannot recall already delivered or in-flight bytes. Stop both ends if the trial fails.
- Success on the transport confirms receipt only. This synthetic trial has no screen capture, live encoding, sound or input. It cannot certify hardware decoding, visual correctness, frame rate or latency.

## Reproduce with disposable loopback

Use the lab's [disposable runner prerequisites](WINDOWS-LAB.md) and a matching locally generated fixture. Run these commands sequentially in this directory.

```sh
cargo fmt --check
cargo clippy --frozen --features setup-test --all-targets -- -D warnings
cargo clippy --frozen --all-features --all-targets -- -D warnings
cargo test --frozen --features setup-test
cargo run --frozen --manifest-path tests/runner/Cargo.toml -- --setup-test /absolute/path/to/fixture
```

The last command selects both `loopback-fixture` and `setup-test`. Only this variant takes a final disposable profile argument, omits native prompts and allows exactly 127.0.0.1. It refuses private LAN addresses. The tests compare the complete binary output against the pinned index and exercise missing authorization, alternate peers, incompatible modes, changed references, midstream revocation, disconnect and blocked or broken pipes. The runner consumes synthetic bytes without opening a display. The Windows build job compiles the separate setup executable and checks the library. Reproducing the complete stream requires the pinned fixture.
