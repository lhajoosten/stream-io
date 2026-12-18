# Stream I/O desktop diagnostics, version 1

Start with runs.csv, newest laptop attempt first. The folder named by run
contains laptop.json and, when matched, host.json. Missing means retryable
while both reports are retained. Unmatched means there was no shared ID.
Each JSON run array encodes the folder name as 16 bytes. The paired flag
indicates a shared ID was established. Check runs.csv for actual receipt.

height, fps, mbps and seconds are targets. recorded_unix_ms is local save
time. Never subtract device clocks. A null measurement is unavailable.
A failed attempt can have events even without a completion summary.

- counts in order contains seconds, exchanged pictures, unused source ticks,
  GDI paints, elapsed milliseconds including approval, compressed bytes,
  longest interior skip in ticks and metrics. Unused ticks include early ends.
- metrics in order contains acquisition details, active host span in µs,
  source to encoded, encoded to send, picture exchange, received to decoded,
  decoded to GDI paint, intervals between GDI paints, full-window ACK wait,
  TLS write, local TCP RTT in µs and retransmitted bytes. Acquisition details
  contain acquisitions, first paints, handoff timing and tick after longest skip.
  Payload Mbps equals 8 times compressed bytes divided by host span in µs.
- Each timing distribution contains sample count, p95, p99, maximum in µs
  and first tick at that maximum. capture_gap and paint_span_us refer to
  first-capture paints only.
- summary contains wait starts, completed wait µs, superseded, hidden and other
  withheld paints, peak outstanding pictures and skipped ticks.
- events and maxima rows contain event code, zero-based source tick, local
  duration in µs and value. Match ticks within one run. Observed counts may
  exceed retained events. Maxima cover the entire observed attempt.
  A full helper pipe can lose markers. GDI paint is not physical display time.

## Event codes

1 capture (0 new, 1 refresh), 2 conversion submission, 3 encoder output,
4 skipped ticks, 5 readback, 6 BGRA conversion, 7 paint, 8 withheld paint
(1 superseded, 2 hidden, 3 other), 9 waiting, 10 wait duration, 11 send,
12 ACK age, 13 receive, 14 decoder handoff, 15 reply, 16 full-window wait,
17 oldest outstanding age, 18 rejected updates, 19 decoder output,
20 encoder input, 21 decoder input. See crates/session/SHARE.md for details.

## Interrupted attempts

interruptions.csv lists the first recorded interruption per device and run.
operation_us measures time spent in the active operation. Compare the last
sent and acknowledged ticks with the last received and replied ticks.
os_error and helper_exit are numeric codes when available. TCP RTT and
retransmitted bytes describe the local socket. Empty fields mean unavailable.
An observed disconnect can follow a failure on the peer. Check both sides.
Older reports have no interruption details.

On the host, encoder_category records error, mismatch or unsupported when
available. encoder_stage names a recognized failure point or reports other.
These fields supplement the first observed failure. Older reports and lost
helper messages can leave both blank. Raw helper output is never exported.

host-only/ holds separate PC records without a matching laptop record.
The PC backup ZIP uses this layout too. Never infer a match from save time.
