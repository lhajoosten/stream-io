#include "annex_b.hpp"
#include "../desktop_trace.hpp"
#include "display_policy.hpp"
#include "encode_policy.hpp"
#include "live_stream.hpp"
#include "share_policy.hpp"

#include <initializer_list>
#include <iostream>
#include <stdexcept>
#include <string>
#include <string_view>

namespace {

using namespace windows_video;
using namespace windows_video::sustained;

#ifdef STREAM_IO_DESKTOP_1440
constexpr bool experimental = true;
#else
constexpr bool experimental = false;
#endif

// 100 or 50 fake QPC units per frame so one-unit boundary errors are observable.
constexpr std::uint64_t frequency = 6'000;
constexpr auto frame_period = frequency / pattern_rate;
constexpr std::uint64_t end = 15 * frequency;

void check(bool passed, const char* message) {
    if (!passed) throw std::runtime_error(message);
}

void check_desktop_trace() {
    using namespace desktop_trace;
    static std::string rows;
    Recorder trace([](const char* line, unsigned size) noexcept {
        rows.append(line, size);
        return true;
    });
    const Clock::time_point start{};
    const auto later = start + std::chrono::microseconds(19);
    trace.acquired(0, 0, 0, start, later);
    trace.acquired(2, 0, 0, later, later);
    trace.acquired(3, 5, 2, start, later);
    trace.acquired(4, 9, 2, start, later);
    check(rows == "SIO1 1 0 19 0\nSIO1 1 2 0 1\nSIO1 4 2 0 1\n"
                  "SIO1 1 3 19 0\nSIO1 18 3 0 2\nSIO1 1 4 19 0\n",
          "refresh, source tick skip and rejected update delta are distinct");
    rows.clear();
    trace.input(true, 0, start);
    trace.input(true, 4, later);
    trace.output(true, 0, later);
    trace.output(true, 4, later);
    check(rows == "SIO1 20 0 0 1\nSIO1 20 4 0 2\nSIO1 3 0 19 1\nSIO1 3 4 0 0\n",
          "encoder timing must follow input order across skipped ticks");
    rows.clear();
    trace.input(false, 5, start);
    trace.output(false, 5, later);
    trace.waiting(true, 5, start);
    trace.waiting(true, 6, later);
    trace.waiting(false, 8, later);
    trace.waiting(false, 9, later);
    check(rows == "SIO1 21 5 0 1\nSIO1 19 5 19 0\nSIO1 9 5 0 0\nSIO1 10 5 19 0\n",
          "decoder timing and a single wait across repeated paints");
    rows.clear();
    trace.interval(Event::readback, 8, later, start);
    trace.interval(Event::readback, 8, start, start + std::chrono::hours(2));
    check(rows.empty(), "invalid timing must not wrap");
    Recorder broken([](const char*, unsigned) noexcept { return false; });
    broken.input(true, 0, start);
    check(!broken.enabled(), "failed trace sink disabled");

    trace.input(true, 7, start);
    trace.output(true, 8, later);
    check(!trace.enabled() && rows == "SIO1 20 7 0 1\n",
          "unmatched output cannot acquire another picture's timing");
}

void check_trace_budget() {
    using namespace desktop_trace;
    constexpr unsigned ticks = 120 * 65 * 60;
    static unsigned lines = 0;
    Recorder trace([](const char* row, unsigned size) noexcept {
        if (!size || row[size - 1] != '\n') return false;
        ++lines;
        return true;
    });
    const auto start = Clock::now();
    for (unsigned tick = 0; tick < ticks; ++tick) {
        trace.input(false, tick, Clock::now());
        trace.output(false, tick, Clock::now());
        for (const auto stage : {Event::readback, Event::convert, Event::paint}) {
            const auto begin = Clock::now();
            trace.interval(stage, tick, begin, Clock::now());
        }
    }
    const auto elapsed = Clock::now() - start;
    check(lines == ticks * 5 && trace.enabled() && !trace.pending(),
          "complete decoder trace must remain bounded across a full run");
    std::cout << "Simulated desktop trace ticks=" << ticks << " rows=" << lines
              << " format_and_clock_us="
              << std::chrono::duration_cast<std::chrono::microseconds>(elapsed).count() << '\n';
}

void expect_failure(const Progress& run, std::string_view stage, std::uint64_t now = end) {
    const auto* reason = run.failure(now);
    check(reason && stage == reason, "unexpected disposition");
}

EncodeOptions parse(std::initializer_list<const char*> args) {
    return parse_encode_options(static_cast<int>(args.size()), args.begin());
}

void check_cli() {
    const auto mode = [](std::initializer_list<const char*> args) { return parse(args).mode; };
    check(mode({"exe", "--list-adapters"}) == EncodeMode::list, "list");
    check(mode({"exe", "--probe", "0"}) == EncodeMode::probe, "probe");
    check(mode({"exe", "--adapter", "4294967295"}) == EncodeMode::smoke, "smoke");
    check(mode({"exe", "--adapter", "1", "--output", "file"}) == EncodeMode::smoke, "save");
    const auto baseline = parse({"exe", "--sustained", "1"});
    check(baseline.mode == EncodeMode::paced && baseline.index == 1 &&
          std::string_view(baseline.preset.name) == "Balanced" &&
          baseline.preset.bitrate_bps == 8'000'000, "paced baseline");
    check(parse({"exe", "--adapter", "1"}).preset.bitrate_bps == 8'000'000 &&
          parse({"exe", "--probe", "1"}).preset.bitrate_bps == 8'000'000, "smoke bitrate");
    const auto preset = [](const char* name, unsigned bps) {
        const auto request = parse({"exe", "--sustained", "7", "--preset", name});
        check(request.mode == EncodeMode::paced && request.index == 7 &&
              std::string_view(request.preset.name) == name && request.preset.bitrate_bps == bps,
              "wrong preset");
        const auto live = parse({"exe", "--live-synthetic", "7", "--preset", name});
        check(live.mode == EncodeMode::live && live.index == 7 &&
              std::string_view(live.preset.name) == name && live.preset.bitrate_bps == bps,
              "wrong live preset");
    };
    preset("Balanced", 8'000'000);
    preset("Low Latency", 5'000'000);
    preset("High Quality", 12'000'000);
    for (const auto* name : {"", "balanced", "Balanced ", "auto", "8000000"}) {
        check(mode({"exe", "--sustained", "1", "--preset", name}) == EncodeMode::invalid,
              "invalid preset");
        check(mode({"exe", "--live-synthetic", "1", "--preset", name}) == EncodeMode::invalid,
              "invalid live preset");
    }
    check(mode({"exe", "--live-synthetic", "1"}) == EncodeMode::invalid, "implicit live preset");
    check(mode({"exe", "--live-synthetic", "1", "--output", "file"}) == EncodeMode::invalid,
          "live fixture");
    check(mode({"exe", "--live-synthetic", "-1", "--preset", "Balanced"}) == EncodeMode::invalid,
          "invalid live adapter");
    for (const auto* other : {"--probe", "--adapter", "--list-adapters"}) {
        check(mode({"exe", other, "1", "--preset", "Balanced"}) == EncodeMode::invalid,
              "preset outside sustained mode");
    }
    check(mode({"exe", "--sustained", "1", "--preset"}) == EncodeMode::invalid, "missing preset");
    check(mode({"exe", "--sustained", "1", "--preset", "Balanced", "--output", "file"}) ==
          EncodeMode::invalid, "preset with fixture");
    check(mode({"exe", "--sustained", "-1", "--preset", "Balanced"}) == EncodeMode::invalid,
          "preset with invalid index");
    check(mode({"exe", "--sustained", "1", "--output", "file"}) == EncodeMode::invalid,
          "sustained fixture");
    check(mode({"exe", "--sustained", "4294967296"}) == EncodeMode::invalid, "overflow");
    check(mode({"exe", "--sustained"}) == EncodeMode::invalid, "missing index");
    check(mode({"exe", "--adapter", "1", "--output", ""}) == EncodeMode::invalid, "empty path");
}

void submit(Progress& run, unsigned id, std::uint64_t now, std::uint64_t accepted) {
    check(run.request(), "unexpected credit overflow");
    bool called = false;
    check(!run.advance(now, [&](unsigned tick, unsigned slot) {
        check(!called && tick == id && slot == run.submitted() % slots, "wrong submission");
        called = true;
        return accepted;
    }), "early EOS");
    check(called, "missed eligible tick");
}

void submit(Progress& run, unsigned id, std::uint64_t now) {
    submit(run, id, now, now);
}

bool idle(Progress& run, std::uint64_t now) {
    return run.advance(now, [](unsigned, unsigned) -> std::uint64_t {
        throw std::runtime_error("submitted without capacity or outside schedule");
    });
}

void check_turnaround(const Progress& run, unsigned eligible, unsigned count,
                      std::uint64_t p50 = 0, std::uint64_t p95 = 0, std::uint64_t maximum = 0) {
    const auto stats = run.turnaround();
    check(stats.eligible == eligible && stats.count == count && stats.missing() == eligible - count,
          "turnaround coverage");
    check(stats.ticks.has_value() == (count != 0), "turnaround availability");
    if (count) {
        check(stats.ticks->p50 == p50 && stats.ticks->p95 == p95 && stats.ticks->maximum == maximum,
              "turnaround ranks");
    }
}

void check_queue() {
    Progress run(frequency);
    check(!idle(run, 0), "unrequested input");
    for (unsigned i = 0; i < slots; ++i) submit(run, i, 100 * i);
    check(run.request() && !idle(run, 500) && run.peak_pending() == 4, "queue full");
    check(!run.output(pts(1), false, 500, 100), "reordered output");
    check(!run.output(pts(4), false, 500, 100), "unsubmitted output");
    check(run.output(0, true, 500, 100), "first output");
    check(!run.output(0, true, 500, 100) && run.pending() == 3, "duplicate output");
    check(!run.advance(500, [](unsigned tick, unsigned slot) {
        check(tick == 5 && slot == 0, "did not skip late tick or recycle slot");
        return 500;
    }), "EOS on queue release");
    check(run.warmup().skipped == 1 && run.pending() == 4, "queue accounting");
    check(idle(run, end) && !idle(run, end + 1), "EOS transition");
    check(run.request() && !idle(run, end + 2), "post-EOS request");
    expect_failure(run, "incomplete-drain");
    for (const auto i : {1, 2, 3, 5}) {
        check(run.output(pts(i), false, end + 2, 100), "drain sample");
    }
    check(run.drain_outputs() == 4 && run.measured().skipped == 600, "drain accounting");
    check_turnaround(run, 0, 0);
    expect_failure(run, "sustained-submission-count", end + 2);

    Progress stalled(frequency);
    for (unsigned i = 0; i < max_credits; ++i) check(stalled.request(), "early overflow");
    check(!stalled.request() && stalled.peak_credits() == max_credits, "unbounded credits");
    check(idle(stalled, end), "missing EOS on starvation");
    check(!stalled.expired(20 * frequency - 1), "early deadline");
    expect_failure(stalled, "sustained-timeout", 20 * frequency);
}

void check_payload_window() {
    Progress run(frequency);
    submit(run, 299, 29'900);
    check(run.output(pts(299), true, 30'000, 10), "late warmup output");
    submit(run, 300, 30'000);
    check(run.output(pts(300), false, 30'000, 1'000), "start inclusive");
    submit(run, 898, end - 200);
    submit(run, 899, end - 100);
    check(!run.output(pts(300), false, end - 3, 20), "duplicate measured sample");
    check(!run.output(pts(899), false, end - 2, 30), "reordered measured sample");
    check(run.output(pts(898), false, end - 1, 2'001), "last eligible output");
    check(run.output(pts(899), false, end, 40), "late pre-EOS output");
    check(idle(run, end + 1), "late EOS");
    check(run.received() == 4 && run.drain_outputs() == 0 && run.outputs().count == 2,
          "wrong measured cadence");
    check(run.measured_payload_bytes() == 3'001 && run.measured_payload_bps() == 2'400,
          "wrong payload window or rate");
    check_turnaround(run, 3, 3, 100, 199, 199);
}

void check_turnaround_boundaries() {
    Progress run(frequency);
    check_turnaround(run, 0, 0);
    submit(run, 299, 29'900, 30'001);
    submit(run, 300, 30'002, 30'005);
    check(run.output(pts(299), true, 30'010, 10), "warmup straddled boundary");
    check_turnaround(run, 1, 0);
    check(run.output(pts(300), false, 30'012, 20), "first measured match");
    check_turnaround(run, 1, 1, 7, 7, 7);

    // Leave gaps and recycle slot 0 from warmup and slot 1 from ID 300.
    for (unsigned id : {894, 896, 897}) submit(run, id, id * 100);
    submit(run, 899, end - 100, end + 1);
    check(!run.output(pts(300), false, end + 2, 30), "duplicate consumed reused slot");
    check(!run.output(pts(895), false, end + 3, 30), "skipped ID consumed slot");
    check(!run.output(pts(899), false, end + 4, 30), "reordered ID consumed slot");
    check(idle(run, end + 5), "late acceptance before EOS");
    expect_failure(run, "incomplete-drain", end + 5);
    check_turnaround(run, 5, 1, 7, 7, 7);
    for (unsigned id : {894, 896, 897}) {
        check(run.output(pts(id), false, end + 10, 30), "drain match");
    }
    check_turnaround(run, 5, 4, 310, 610, 610);
    check(run.output(pts(899), false, end + 16, 40), "late input drain match");
    check_turnaround(run, 5, 5, 310, 610, 610);
    check(run.received() == 6 && run.drain_outputs() == 4 && run.measured().skipped == 595 &&
          run.inputs().count == 4 && run.outputs().count == 1 && run.measured_payload_bytes() == 20,
          "turnaround affected cadence or payload");
    expect_failure(run, "sustained-submission-count", end + 16);
}

void check_invalid_times() {
    Progress run(frequency);
    submit(run, 300, 30'000, 30'005);
    check(run.output(pts(300), true, 30'004, 10), "output before acceptance");
    check_turnaround(run, 1, 0);
    submit(run, 301, 30'100, 30'099);
    check(run.output(pts(301), false, 30'105, 10), "acceptance before submission");
    check_turnaround(run, 2, 0);
    submit(run, 302, 30'200);
    check(run.output(pts(302), false, 30'200, 10), "zero tick duration");
    check_turnaround(run, 3, 1, 0, 0, 0);
    submit(run, 303, 30'300);
    submit(run, 304, 30'400);
    check(run.output(pts(303), false, 30'500, 10), "valid delayed output");
    check(run.output(pts(304), false, 30'499, 10), "clock reversed between outputs");
    check_turnaround(run, 5, 2, 0, 200, 200);
    check(run.outputs().count == 5 && run.measured_payload_bytes() == 50 && !run.pending(),
          "timing excluded matched outputs");

    // Both endpoints can regress independently, even on a reused slot.
    // The cadence at each stage is still monotone in this run.
    Progress complete(frequency);
    for (unsigned id = 300; id < 900; ++id) {
        const auto due = id * 100;
        submit(complete, id, due, id == 304 ? due - 1 : due + 2);
        check(complete.output(pts(id), id % 60 == 0, id == 899 ? due + 1 : due + 5, 10),
              "invalid timing rejected matched ID");
    }
    check(idle(complete, end) && !complete.failure(end) && complete.inputs().count == 600 &&
          complete.outputs().count == 600 && complete.measured_payload_bytes() == 6'000,
          "invalid timing changed disposition or totals");
    check_turnaround(complete, 600, 598, 3, 3, 3);
}

void check_turnaround_ranks() {
    Progress run(max_qpc_frequency);
    constexpr std::uint64_t step = 10'000'000;
    for (unsigned id = 300; id < 900; ++id) {
        const auto due = (id * max_qpc_frequency + pattern_rate - 1) / pattern_rate;
        submit(run, id, due);
        // Descending delays, including values larger than a 32-bit tick count.
        check(run.output(pts(id), id % 60 == 0, due + (900 - id) * step, 10), "rank sample");
        if (id == 319) check_turnaround(run, 20, 20, 590 * step, 599 * step, 600 * step);
    }
    const auto complete = 15 * run.frequency();
    check(idle(run, complete) && !run.failure(complete), "full rank run failed");
    check_turnaround(run, 600, 600, 300 * step, 570 * step, 600 * step);
}

void check_failed_submission() {
    Progress run(frequency);
    check(run.request(), "initial credit");
    bool failed = false;
    try {
        run.advance(30'000, [](unsigned, unsigned) -> std::uint64_t {
            throw std::runtime_error("mock ProcessInput error");
        });
    } catch (const std::runtime_error&) {
        failed = true;
    }
    check(failed && !run.pending() && !run.submitted(), "failed input counted");
    check(!run.output(pts(300), true, 30'000, 100), "failed input became eligible");
    check_turnaround(run, 0, 0);
}

template<class Skip>
Progress simulate(Skip skip, unsigned output_delay = 0, unsigned idr_interval = 60) {
    Progress run(frequency);
    for (unsigned id = 0; id < 900; ++id) {
        if (skip(id)) continue;
        const auto now = id * 100;
        submit(run, id, now);
        check(!idle(run, now), "repeated scheduler tick");
        const auto validated = now + output_delay;
        if (validated >= end) check(idle(run, end), "EOS before last output");
        check(run.output(pts(id), run.received() % idr_interval == 0, validated, 8 * 1024 * 1024),
              "output");
    }
    if (!run.draining()) check(idle(run, end), "on-time EOS");
    return run;
}

void check_limits() {
    const auto none = [](unsigned) { return false; };
    const auto exact = simulate(none);
    check(!exact.failure(end) && exact.received() == 900 && exact.submitted() == 900,
          "expected complete run");
    check(exact.measured_payload_bytes() == 5'033'164'800ULL &&
          exact.measured_payload_bps() == 4'026'531'840ULL, "payload overflow");
    for (unsigned i = 0; i < measured_seconds; ++i) {
        check(exact.inputs().bins[i] == 60 && exact.outputs().bins[i] == 60, "wrong bins");
    }
    check(pts(0) == 0 && pts(1) == 166666 && pts(2) == 333333 && pts(900) == 150000000,
          "PTS rounding");
    const auto delayed = simulate(none, 100);
    check(!delayed.failure(end) && delayed.outputs().count == 599 &&
          delayed.drain_outputs() == 1 && delayed.outputs().bins[0] == 59, "phase leak");
    check(delayed.measured_payload_bytes() == 599ULL * 8 * 1024 * 1024, "drain payload leak");
    check_turnaround(delayed, 600, 600, 100, 100, 100);
    expect_failure(simulate(none, 0, 61), "sustained-idr-interval");

    const auto skip12 = [](unsigned i) { return i >= 300 && i % 50 == 0; };
    const auto at_limit = simulate(skip12);
    check(!at_limit.failure(end) && at_limit.measured().skipped == 12, "drop limit");
    check_turnaround(at_limit, 588, 588, 0, 0, 0);
    expect_failure(simulate(skip12, 100), "sustained-output-count");
    expect_failure(simulate([&](unsigned i) { return skip12(i) || i == 888; }),
                   "sustained-submission-count");

    const auto start = [](unsigned i) { return i >= 300 && i < 306; };
    check(!simulate(start).failure(end), "exact 100ms gap");
    expect_failure(simulate(start, 1), "sustained-output-stall");
    expect_failure(simulate([](unsigned i) { return i >= 894; }), "sustained-submission-stall");
    expect_failure(simulate([](unsigned i) { return i >= 400 && i < 406; }),
                   "sustained-submission-stall");
}

template <typename Action>
void rejects(Action action) {
    try {
        action();
    } catch (const std::exception&) {
        return;
    }
    throw std::runtime_error("expected rejection");
}

void check_display_scope() {
    using namespace windows_video::display;
    const auto select = [](std::initializer_list<const char*> args) {
        return display::parse(static_cast<int>(args.size()), args.begin());
    };
    constexpr auto flag = "--local-display-once";
    constexpr auto device = "0x2704";
    constexpr auto luid = "00000001:FFFFFFFF";
    constexpr auto output = "DISPLAY12";
    const auto selection = select({"exe", flag, "2", "0", device, luid, output});
    check(selection && selection->adapter == 2 && selection->output == 0 &&
          selection->expected.device == 0x2704 && selection->expected.luid.low == 0xffffffff &&
          selection->display == output, "selected display identity");
    check(parse({"exe", flag, "2", "0", device, luid, output}).mode == EncodeMode::invalid,
          "synthetic binary accepted display mode");
    check(!select({"exe", "--live-synthetic", "2", "--preset", "Balanced"}) &&
          !select({"exe", "--adapter", "2", "--output", "file"}) &&
          !select({"exe", flag, "2", "0", device, luid}) &&
          !select({"exe", flag, "2", "0", device, luid, output, "--output", "file"}) &&
          !select({"exe", flag, "2", "0", device, luid, output, "--preset", "Balanced"}) &&
          !select({"exe", flag, "02", "0", device, luid, output}) &&
          !select({"exe", flag, "0", "4294967296", device, luid, output}) &&
          !select({"exe", flag, "2", "0", "0x0000", luid, output}) &&
          !select({"exe", flag, "2", "0", "0xZZZZ", luid, output}) &&
          !select({"exe", flag, "2", "0", device, "00000000:00000000", output}) &&
          !select({"exe", flag, "2", "0", device, luid, "DISPLAY01"}),
          "display CLI did not fail closed");

    constexpr auto name = LR"(\\.\DISPLAY12)";
    const host_routing::OutputIdentity original{3, -1920, -180, 0, 900};
    const auto reject = [&](host_routing::OutputIdentity observed) {
        return reject_output(*selection, true, true, true, name, observed, original);
    };
    check((reject(original) != nullptr) == experimental && reject({0, -1920, -180, 0, 900}) &&
          reject({4, -1920, -180, 0, 900}) && reject({3, -1919, -180, 1, 900}) &&
          reject_output(*selection, false, true, true, name, original, original) &&
          reject_output(*selection, true, false, true, name, original, original) &&
          reject_output(*selection, true, true, false, name, original, original) &&
          reject_output(*selection, true, true, true, LR"(\\.\DISPLAY1)", original, original),
          "changed output accepted");
    const host_routing::OutputIdentity wrong_mode{3, 0, 0, 2560, 1440};
    check(reject_output(*selection, true, true, true, name, wrong_mode, wrong_mode),
          "unsupported dimensions accepted");
    const host_routing::Adapter actual{0x10de, 0x2704, {1, 0xffffffff}, false};
    const auto eligible = [&](host_routing::Adapter adapter) {
        return !host_routing::adapter_rejection(adapter, selection->expected);
    };
    check(eligible(actual) && !eligible({0x10de, 0x2704, {1, 1}, false}) &&
          !eligible({0x10de, 1, actual.luid, false}) &&
          !eligible({0x1234, 0x2704, actual.luid, false}) &&
          !eligible({0x10de, 0x2704, actual.luid, true}), "wrong adapter accepted");

    std::string calls;
    const auto verify = [&] { calls += 'v'; };
    const auto allow = [&] { calls += 'y'; return true; };
    const auto run = [&] { calls += 'r'; };
    const auto stopped = [&] { throw std::runtime_error("stop or removed display"); };
    rejects([&] { approved_run(stopped, allow, run); });
    rejects([&] { approved_run(verify, [] { return false; }, run); });
    check(calls == "v", "started after denied consent");
    calls.clear();
    rejects([&] { approved_run([&] { if (!calls.empty()) stopped(); verify(); }, allow, run); });
    check(calls == "vy", "started after display changed during consent");
    calls.clear();
    approved_run(verify, allow, run);
    approved_run(verify, allow, run);
    check(calls == "vyvrvyvr", "consent reused");
}

void check_share_displays() {
    using namespace windows_video::display;
    constexpr auto flag = "--list-share-displays";
    const auto list = [](std::initializer_list<const char*> args) {
        return share::parse_inventory(static_cast<int>(args.size()), args.begin());
    };
    check(list({"exe", flag, "0"}) == 0 && list({"exe", flag, "15"}) == 15 &&
          !list({"exe", flag}) && !list({"exe", flag, "0", "extra"}) &&
          !list({"exe", "--share-display-once", "0"}) &&
          parse({"exe", flag, "0"}).mode == EncodeMode::invalid, "inventory CLI");
    for (const auto* token : {"", "00", "+1", "-1", "16", "1 ", "4294967296"}) {
        check(!list({"exe", flag, token}), "invalid inventory adapter");
    }

    constexpr auto name = LR"(\\.\DISPLAY42)";
    check(share::display_label(name) == "DISPLAY42" &&
          share::display_label(LR"(\\.\DISPLAY01)").empty() &&
          share::display_label(L"DISPLAY1").empty() &&
          share::display_label(L"\\\\.\\DISPLAY1\n").empty() &&
          share::display_label(L"\\\\.\\DISPLAY\u0131").empty(), "non-canonical display name");

    constexpr host_routing::Expected expected{0x2704, {0, 0x16e4e}};
    constexpr Selection selected{0, 1, expected, "DISPLAY42"};
    constexpr host_routing::OutputIdentity left{1, -2560, -180, 0, 1260};
    constexpr host_routing::OutputIdentity right{2, 0, 0, 2560, 1440};
    constexpr host_routing::OutputIdentity hd{1, 0, 0, 1920, 1080};
    const auto source = source_size(left, Purpose::share);
    check(source && source->width == 2560 && source->height == 1440 &&
          encoded_size.width == (pattern_height > 1440 ? 2880u : experimental ? 2560u : 1920u) &&
          encoded_size.height == (experimental ? pattern_height : 1080u) &&
          picture_size.width * 9 == picture_size.height * 16 &&
          picture_left == (pattern_height == 1600 ? 32u : 0u) &&
          picture_top == (pattern_height == 1800 ? 90u : pattern_height == 1600 ? 8u : 0u) &&
          !source_size({2, 0, 0, 2880, 1600}, Purpose::share) &&
          !source_size({2, 0, 0, 2880, 1800}, Purpose::share) &&
          source_size(hd, Purpose::share).has_value() == !experimental &&
          (reject_output(selected, true, true, true, name, hd, hd, Purpose::share) != nullptr)
              == experimental &&
          !source_size(left, Purpose::local) &&
          !source_size({2, 0, 0, 1440, 2560}, Purpose::share) &&
          !source_size({2, 0, 0, 2560, 1080}, Purpose::share) &&
          !source_size({2, 0, 0, 3840, 2160}, Purpose::share) &&
          !source_size({2, INT32_MIN, 0, INT32_MAX, 1440}, Purpose::share),
          "unexpected capture or encoded dimensions");
    const auto blocked = [&](host_routing::OutputIdentity actual, bool sdr = true) {
        return reject_output(selected, true, true, sdr, name, actual, left, Purpose::share);
    };
    check(!blocked(left) && blocked(left, false) && blocked(right) && blocked(hd) &&
          blocked({1, -2560, 0, 0, 1440}) &&
          reject_output(selected, true, false, true, name, left, left, Purpose::share) &&
          reject_output(selected, true, true, true, LR"(\\.\DISPLAY1)", left, left, Purpose::share),
          "changed share route accepted");

    const auto first = share::inventory_line({0, 0, expected, "DISPLAY1"}, *source);
    const auto second = share::inventory_line(selected, *source);
    check(first + second == "DISPLAY1 0 0x2704 00000000:00016E4E 2560 1440\n"
                            "DISPLAY42 1 0x2704 00000000:00016E4E 2560 1440\n",
          "dual display inventory");
    const auto largest = share::inventory_line(
        {15, 15, {0xabcd, {0xf0000000, 0xffffffff}}, "DISPLAY99999"}, {1920, 1080});
    check(largest == "DISPLAY99999 15 0xABCD F0000000:FFFFFFFF 1920 1080\n" &&
          largest.size() <= 80 && largest.size() * share::inventory_limit <= 1280,
          "inventory bounds");
    rejects([&] { share::inventory_line({0, 16, expected, "DISPLAY1"}, *source); });
    rejects([&] { share::inventory_line({0, 1, expected, "DISPLAY1\n"}, *source); });
    rejects([&] { share::inventory_line({0, 1, {}, "DISPLAY1"}, *source); });
}

void check_share_policy() {
    using namespace display::share;
    const auto select = [](std::initializer_list<const char*> args) {
        return display::share::parse(static_cast<int>(args.size()), args.begin());
    };
    constexpr auto flag = "--share-display-once";
    constexpr auto device = "0x2704";
    constexpr auto luid = "00000001:FFFFFFFF";
    constexpr auto output = "DISPLAY12";
    const std::initializer_list<const char*> args{"exe", flag, "2", "0", device, luid, output};
    const auto request = select(args);
    check(request && request->duration == ShareDuration::trial &&
          request->selection.adapter == 2 && request->selection.output == 0 &&
          request->selection.display == output && request->selection.expected.device == 0x2704 &&
          request->selection.expected.luid.low == 0xffffffff, "share selection");
    check(!display::parse(static_cast<int>(args.size()), args.begin()) &&
          parse_encode_options(static_cast<int>(args.size()), args.begin()).mode ==
              EncodeMode::invalid, "non-sharing executable accepted share command");
    check(!select({"exe", "--list-share-displays", "0"}) &&
          !select({"exe", "--live-synthetic", "0", "--preset", "Balanced"}) &&
          !select({"exe", "--local-display-once", "2", "0", device, luid, output}) &&
          !select({"exe", flag, "2", "0", device, luid, output, "--output", "file"}) &&
          !select({"exe", flag, "2", "0", device, luid, output, "--preset", "Balanced"}) &&
          !select({"exe", flag, "2", "00", device, luid, output}) &&
          !select({"exe", flag, "2", "0", device, luid, "DISPLAY01"}) &&
          !select({"exe", flag, "2", "0", device, "0:0", output}), "invalid share command");

    constexpr auto session_flag = "--share-display-session";
    const std::initializer_list<const char*> extended{
        "exe", session_flag, "2", "0", device, luid, output};
    const auto session = select(extended);
    check(session && session->duration == ShareDuration::session &&
          session->selection.display == output &&
          !select({"exe", session_flag, "2", "0", device, luid, output, "--repeat"}) &&
          !select({"exe", session_flag, "2", "0", device, luid, "DISPLAY00"}) &&
          !display::parse(static_cast<int>(extended.size()), extended.begin()) &&
          parse_encode_options(static_cast<int>(extended.size()), extended.begin()).mode ==
              EncodeMode::invalid, "explicit session selection");
    check(request->preset.bitrate_bps == pattern_bitrate &&
          session->preset.bitrate_bps == pattern_bitrate &&
          !request->preset.overrides_display_bitrate() &&
          !session->preset.overrides_display_bitrate(), "changed default display bitrate");
    for (const auto* command : {flag, session_flag}) {
        const auto duration = std::string_view(command) == flag
            ? ShareDuration::trial : ShareDuration::session;
        for (const auto* rate : {"120", "240"}) {
            using namespace std::string_view_literals;
            const auto chosen = select({"exe", command, "2", "0", device, luid, output, "--mbps", rate});
            const bool lower = rate == "120"sv;
            check(chosen && chosen->selection.display == output &&
                  chosen->duration == duration &&
                  chosen->preset.overrides_display_bitrate() &&
                  chosen->preset.bitrate_bps == (lower ? 120'000'000u : 240'000'000u),
                  "wrong bitrate override");
            live::Stream wire(chosen->preset, chosen->duration);
            std::string bytes;
            const auto write = [&](std::string_view data) { bytes += data; };
            wire.frame(0, 100, 101, "x", write);
            wire.frame(1, 200, 201, "y", write);
            const auto expected = lower ? "\x07\x27\x0e\x00"sv : "\x0e\x4e\x1c\x00"sv;
            check(bytes.size() == 66 && bytes.substr(8, 4) == expected &&
                  bytes.substr(41, 4) == expected, "SIO1 override changed");
            rejects([&] { wire.frame(2, 300, 301, std::string(live::max_payload + 1, 'x'), write); });
            check(bytes.size() == 66, "oversize override AU escaped");
        }
        for (const auto* rate : {"", "0", "8", "60", "119", "121", "241", "0120", "240 ",
                                 "+120", "120.0", "120000000", "4294967296"}) {
            check(!select({"exe", command, "2", "0", device, luid, output, "--mbps", rate}),
                  "accepted invalid bitrate");
        }
        check(!select({"exe", command, "2", "0", device, luid, output, "--mbps"}) &&
              !select({"exe", command, "--mbps", "120", "2", "0", device, luid, output}) &&
              !select({"exe", command, "2", "0", device, luid, output, "--mbps", "120", "--mbps", "240"}) &&
              !select({"exe", command, "2", "0", device, luid, output, "--mbps", "240", "x"}),
              "accepted misplaced or repeated override");
    }
    check(!select({"exe", "--local-display-once", "2", "0", device, luid, output, "--mbps", "120"}) &&
          !select({"exe", "--list-share-displays", "0", "--mbps", "240"}) &&
          ::parse({"exe", "--live-synthetic", "2", "--mbps", "120"}).mode == EncodeMode::invalid &&
          ::parse({"exe", "--sustained", "2", "--mbps", "240"}).mode == EncodeMode::invalid,
          "desktop bitrate exposed to unrelated commands");
    struct DurationCase { const char* command; ShareDuration duration; unsigned seconds; const char* digits; };
    for (const auto& test : {DurationCase{"--share-display-1m", ShareDuration::minutes_1, 60, "001"},
                             DurationCase{"--share-display-5m", ShareDuration::minutes_5, 300, "005"},
                             DurationCase{"--share-display-15m", ShareDuration::minutes_15, 900, "015"},
                             DurationCase{"--share-display-60m", ShareDuration::minutes_60, 3600, "060"}}) {
        const auto chosen = select({"exe", test.command, "2", "0", device, luid, output, "--mbps", "240"});
        check(chosen && chosen->duration == test.duration && chosen->preset.bitrate_bps == 240'000'000,
              "duration launch and bitrate");
        const char profile = pattern_rate == 120 ? (pattern_height == 1440 ? 'C' : pattern_height == 1600 ? 'D' : 'E')
                                                 : (pattern_height == 1440 ? 'B' : 'A');
        const auto marker = std::string("M") + profile + test.digits + " ";
        const auto peer = marker + "0123456789ABCDEF\n";
        check(peer_hint(peer, test.duration) == "0123456789ABCDEF" &&
              peer_hint(peer, ShareDuration::session).empty() && peer_hint(peer).empty(), "duration greeting");
        for (char other : {'A', 'B', 'C', 'D', 'E'}) {
            if (other != profile) check(peer_hint(std::string("M") + other + test.digits + " 0123456789ABCDEF\n", test.duration).empty(), "wrong profile greeting");
        }
        for (const auto* digits : {"001", "005", "015", "060", "000", "065"}) {
            if (std::string_view(digits) != test.digits)
                check(peer_hint(std::string("M") + profile + digits + " 0123456789ABCDEF\n", test.duration).empty(), "wrong duration greeting");
        }
        Consent consent(0, test.duration);
        consent.approve(1);
        check(consent.status(1 + 1000ULL * (test.seconds + 15) - 1) == State::sharing &&
              consent.status(1 + 1000ULL * (test.seconds + 15)) == State::failed, "consent deadline");
        Progress progress(frequency, test.duration);
        check(progress.session() && progress.duration() == test.seconds * frequency &&
              !progress.expired((test.seconds + 5) * frequency - 1) &&
              progress.expired((test.seconds + 5) * frequency), "duration schedule");
        const auto discard = [](std::string_view) {};
        live::Stream wire(share_preset, test.duration);
        wire.frame(0, 100, 101, "x", discard);
        wire.frame(test.seconds * pattern_rate - 1, 100 + test.seconds * 1'000'000ULL, 100 + test.seconds * 1'000'000ULL, "x", discard);
        rejects([&] { wire.frame(test.seconds * pattern_rate, 100 + test.seconds * 1'000'000ULL, 100 + test.seconds * 1'000'000ULL, "x", discard); });
        live::Stream span(share_preset, test.duration);
        span.frame(0, 100, 101, "x", discard);
        rejects([&] { span.frame(1, 101 + test.seconds * 1'000'000ULL, 101 + test.seconds * 1'000'000ULL, "x", discard); });
    }
    check(!select({"exe", "--share-display-01m", "2", "0", device, luid, output}) &&
          !select({"exe", "--share-display-65m", "2", "0", device, luid, output}), "invalid duration launch");
    constexpr std::string_view trials[] = {"VIEW1 ", "QHD15 ", "H1415 ", "H1615 ", "H1815 "};
    constexpr std::string_view sessions[] = {"PLAY1 ", "QHD65 ", "H1465 ", "H1665 ", "H1865 "};
    constexpr auto profile = pattern_rate == 120
        ? (pattern_height == 1440 ? 2u : pattern_height == 1600 ? 3u : 4u)
        : (experimental ? 1u : 0u);
    const auto greet = [](std::string_view marker) {
        return std::string(marker) + "0123456789ABCDEF\n";
    };
    const auto greeting = greet(trials[profile]);
    const auto playing = greet(sessions[profile]);
    check((!peer_hint(greet("T1415 ")).empty()) == (profile == 2) &&
          peer_hint(greet("T1415 "), session->duration).empty(), "automatic tests require 1440p120 trial");
    for (unsigned i = 0; i < 5; ++i) {
        if (i == profile) continue;
        check(peer_hint(greet(trials[i])).empty() &&
              peer_hint(greet(sessions[i]), session->duration).empty(), "accepted wrong desktop profile");
    }
    check(peer_hint(playing, session->duration) == "0123456789ABCDEF" &&
          peer_hint(playing, request->duration).empty() &&
          peer_hint(greeting, session->duration).empty() &&
          std::wstring_view(duration_label(session->duration)) == L"up to 65 minutes" &&
          std::wstring_view(duration_label(request->duration)) == L"up to 15 seconds",
          "session and trial scopes crossed");
    check(peer_hint(greeting) == "0123456789ABCDEF", "peer hint");
    for (std::size_t n = 0; n < greeting.size(); ++n) {
        check(peer_hint(greeting.substr(0, n)).empty(), "truncated control pipe");
    }
    for (auto bad : {"VIEW1 0123456789ABCDEF\r\n", "VIEW1 0123456789ABCDEF\nX",
                     "VIEW2 0123456789ABCDEF\n", "VIEW1 0123456789ABCDEf\n",
                     "VIEW1 0123456789ABCDEG\n", "VIEW1 0123456789ABCDE\n\n"}) {
        check(peer_hint(bad).empty(), "invalid greeting");
    }

    Consent expired(10);
    check(expired.status(30'009) == State::waiting && expired.status(30'010) == State::failed,
          "prompt lifetime");
    expired.approve(30'010);
    check(expired.status(30'010) == State::failed, "late confirmation started sharing");
    Consent denied(10);
    denied.cancel();
    denied.approve(11);
    check(denied.status(12) == State::cancelled, "cancel ignored");
    Consent removed(10);
    removed.fail();
    removed.approve(11);
    check(removed.status(12) == State::failed, "lost route resumed");
    Consent approved(10);
    approved.approve(30'009);
    check(approved.status(55'008) == State::sharing && approved.status(55'009) == State::failed,
          "capture lifecycle exceeded approval");

    Consent extended_prompt(0, ShareDuration::session);
    extended_prompt.approve(30'000);
    check(extended_prompt.status(30'000) == State::failed, "long prompt gained extra time");
    Consent extended_run(0, ShareDuration::session);
    extended_run.approve(10);
    check(extended_run.status(3'915'009) == State::sharing &&
          extended_run.status(3'915'010) == State::failed, "session grant timeout");
    Consent interrupted(0, ShareDuration::session);
    interrupted.approve(10);
    interrupted.cancel();
    interrupted.approve(3'899'000);
    check(interrupted.status(3'899'000) == State::cancelled, "late Stop restarted session");

    // Stop after a short write, while blocked, or before the trailer.
    for (int first : {0, 1, 2}) {
        Consent grant(0);
        grant.approve(1);
        std::string sent;
        const auto write = [&](std::string_view bytes) {
            live::write_all(bytes, 10, [] { return 2; }, [&](std::string_view part) {
                if (!first) return std::size_t{0};
                if (first == 1) {
                    sent.push_back(part.front());
                    grant.cancel();
                    return std::size_t{1};
                }
                sent += part;
                return part.size();
            }, [&] { grant.cancel(); }, [&] {
                if (grant.status(2) != State::sharing) throw std::runtime_error("stopped");
            });
        };
        live::Stream stream(share_preset);
        rejects([&] {
            stream.frame(0, 200, 201, "test", write);
            grant.cancel();
            stream.finish(write);
        });
        check(sent.size() == (first == 2 ? std::size_t{36} : static_cast<std::size_t>(first)) &&
              sent.find("END1") == sent.npos && grant.status(2) == State::cancelled,
              "bytes after Stop");
    }
}

void check_display_updates() {
    using namespace windows_video::display;
    struct FakeDuplication {
        int releases = 0;
        int ReleaseFrame() { ++releases; return -1; }
    } mock;
    rejects([&] {
        Lease lease(mock);
        throw std::runtime_error("stop during acquisition");
    });
    {
        Lease lease(mock);
        check(lease.release() == -1, "hidden release failure");
        rejects([&] { lease.release(); });
    }
    check(mock.releases == 2, "leaked or double-released acquisition");
    Updates images;
    constexpr std::uint64_t epoch = 20'000;
    const auto accept = [&](std::int64_t timestamp, std::uint64_t now, bool masked = false) {
        return images.accept(timestamp, masked, now, epoch, frequency);
    };
    check(!accept(0, epoch) && !accept(19'999, epoch) &&
          !accept(20'000, 20'601) && accept(20'001, 20'601) &&
          !accept(20'001, 20'602) && images.skipped == 3 && images.pointer_only == 1,
          "stale or pointer-only image");
    rejects([&] { accept(0, 21'000, true); });
    rejects([&] { accept(20'999, 21'000, true); });
    rejects([&] { accept(21'001, 21'000); });
    rejects([&] { accept(20'000, 21'000); });
    rejects([&] { accept(-1, 21'000); });
    rejects([&] { accept(0, epoch - 1); });

    Progress run(frequency);
    unsigned attempts = 0;
    const auto poll = [&](std::uint64_t now, std::uint64_t next, bool fresh) {
        return poll_due(run, now, epoch, [&](std::uint64_t deadline) {
            ++attempts;
            check(deadline == epoch + end, "moving display deadline");
            return fresh;
        }, [&] { return epoch + next; });
    };
    check(!poll(500, 500, true) && !attempts, "acquired without credit");
    check(run.request() && !poll(505, 506, false) && poll(507, 508, true) == 0 &&
          attempts == 2 && !run.submitted(), "timeout consumed credit or skipped tick zero");
    check(!run.advance(0, [](unsigned, unsigned) { return 509; }), "early display EOS");
    check(run.request() && poll(510, 701, true) == 701, "submitted stale tick after delay");
    check(!run.advance(701, [](unsigned tick, unsigned) {
        check(tick == 701 / frame_period, "wrong refreshed ID");
        return 702;
    }), "early display EOS");
    check(run.request() && !poll(703, 704, true) && attempts == 3, "repeated same tick");
    rejects([&] { poll(800, 799, true); });
    check(poll(end - 1, end, true) == end && idle(run, end) && !poll(end, end, true),
          "acquisition crossed deadline or continued into drain");
    Progress full(frequency);
    for (unsigned i = 0; i < slots; ++i) submit(full, i, i * frame_period);
    check(full.request() && !poll_due(full, 900, epoch, [](auto) -> bool {
        throw std::runtime_error("acquired with full queue");
    }, [] { return epoch + 900; }), "submitted with full queue");
}

void check_conversion_deadline(ShareDuration duration, std::uint64_t late) {
    using namespace windows_video::display;
    Progress run(frequency, duration);
    const auto deadline = run.duration();
    const auto last = static_cast<unsigned>(deadline / frame_period - 1);
    submit(run, last - 1, deadline - 2 * frame_period);
    CaptureUpdates<Purpose::share> share;
    const auto start = deadline - 3;
    check(share.observe(start, false, start, start + 1, 0, frequency, [] {}) &&
          run.request(), "missing final poll or credit");
    const auto eos = run.advance(start + 1, [&](unsigned tick, unsigned) {
        check(tick == last, "wrong final tick");
        check(share.before_submit(deadline + late, deadline, frequency),
              "conversion crossing the deadline failed the share");
        return deadline + late;
    });
    check(eos && run.submitted() == 1 && run.pending() == 1 && !live::drained(run),
          "counted an unsubmitted final frame or lost pending output");
    check(run.output(pts(last - 1), true, deadline + late + 1, 1) &&
          live::drained(run) && !idle(run, deadline + late + 2), "drain or duplicate EOS");
}

void check_idle_share(ShareDuration duration) {
    using namespace windows_video::display;
    constexpr std::uint64_t epoch = 20'000;
    Progress run(frequency, duration);
    CaptureUpdates<Purpose::share> share;
    live::Stream wire(share_preset, duration);
    unsigned copies = 0;
    const auto observe = [&](std::optional<std::int64_t> present, std::uint64_t start,
                             bool masked = false) {
        return share.observe(present, masked, start, start + 1, epoch, frequency,
                             [&] { ++copies; });
    };
    check(!observe(std::nullopt, epoch) && !observe(0, epoch + 10) &&
          !observe(epoch - 1, epoch + 20) && !observe(epoch, epoch + 700) && !copies,
          "shared an uninitialized or pre-approval surface");

    // Late first image, six seconds still, pointer activity, motion and idle again.
    std::uint64_t acquisition = 0;
    constexpr unsigned ticks = 10 * pattern_rate;
    for (unsigned i = 0; i < ticks; ++i) {
        const auto elapsed = 900 + i * frame_period;
        const auto started = epoch + elapsed;
        const bool changed = !i || (i >= 7 * pattern_rate && i < 8 * pattern_rate);
        std::optional<std::int64_t> present;
        if (changed) {
            acquisition = started;
            present = started - 10;
        } else if (i >= 6 * pattern_rate && i < 7 * pattern_rate) {
            present = 0;
        }
        check(run.request(), "lost idle credit");
        const auto due = poll_due(run, elapsed, epoch, [&](auto) {
            return observe(present, started);
        }, [&] { return started + 1; });
        check(due && !run.advance(*due, [&](unsigned tick, unsigned) {
            check(tick == (i ? i + 900 / frame_period : 0) && share.source_qpc() == acquisition,
                  "idle acquisition timestamp or encode tick changed");
            check(share.before_submit(started + 2, epoch + run.duration(), frequency) &&
                  !share.take(started + 2, epoch + run.duration(), frequency),
                  "expected exactly one submission per valid poll");
            return elapsed + 2;
        }), "missed idle submission");
        const auto tick = run.expected_id();
        check(run.output(pts(tick), tick % 60 == 0, elapsed + 3, 1), "idle output mismatch");
        wire.frame(tick, live::microseconds(share.source_qpc(), frequency),
                   live::microseconds(started + 3, frequency), "x", [](std::string_view) {});
    }
    check(run.received() == ticks && copies == 1 + pattern_rate, "idle refresh copied the desktop again");

    const auto now = epoch + 62'000;
    check(!observe(now - 700, now) && !observe(std::nullopt, now + 50) &&
          !observe(0, now + 100), "repeated a superseded surface");
    check(observe(now + 200, now + 200) && !observe(now + 200, now + 300) &&
          !observe(std::nullopt, now + 400), "submitted after an invalid duplicate");
    check(observe(now + 500, now + 500) && observe(std::nullopt, now + 600) &&
          !share.before_submit(now + 1201, epoch + end, frequency), "submitted after stalled poll");
    check(observe(0, now + 1300) && !share.take(now + 1300, epoch + end, frequency),
          "submitted after clock regression");
    check(observe(std::nullopt, now + 1400) && !share.take(now + 1401, now + 1401, frequency),
          "idle submission crossed deadline");
    rejects([&] { observe(std::nullopt, now); });
    rejects([&] { observe(0, now + 1500, true); });
    check(!share.take(now + 1502, epoch + end, frequency), "protected pointer enabled refresh");
    check(observe(now + 1600, now + 1600) && observe(std::nullopt, now + 1700), "idle recovery");
    share.stop();
    check(!share.take(now + 1701, epoch + end, frequency) &&
          !observe(std::nullopt, now + 1800), "stop retained a reusable surface");

    CaptureUpdates<Purpose::local> local;
    check(local.observe(now - 5, false, now, now + 1, epoch, frequency, [] {}) &&
          local.source_qpc() == now - 5 &&
          !local.observe(0, false, now + 10, now + 11, epoch, frequency, [] {}) &&
          !local.observe(std::nullopt, false, now + 20, now + 21, epoch, frequency, [] {}),
          "local diagnostic repeated a surface or changed its measurement clock");
}

void check_session_schedule() {
    using namespace std::string_view_literals;
    constexpr auto session = ShareDuration::session;
    constexpr auto deadline = 3'900 * frequency;
    static_assert(session_ticks == (pattern_rate == 120 ? 468'000 : 234'000) &&
                  pts(session_ticks) == 39'000'000'000);
    rejects([] { PatternSchedule schedule(frequency, 0, 3'900); });
    rejects([] { Progress invalid(0, ShareDuration::session); });
    rejects([] { Progress invalid(max_qpc_frequency + 1, ShareDuration::session); });
    rejects([] { live::Stream invalid(encode_presets[1], ShareDuration::session); });

    Progress run(frequency, session);
    live::Stream wire(share_preset, session);
    const auto discard = [](std::string_view) {};
    live::Stream overrun(share_preset, session);
    overrun.frame(0, 100, 101, "x", discard);
    rejects([&] { overrun.frame(1, 3'900'000'101, 3'900'000'102, "x", discard); });
    overrun.frame(1, 3'900'000'100, 3'901'000'100, "x", discard);
    check(within_session_span(UINT64_MAX - 100, UINT64_MAX) &&
          !within_session_span(UINT64_MAX, 0), "source span overflow");
    check(run.session() && run.duration() == deadline && !run.can_submit(0),
          "unexpected session deadline or credit");
    // Run the entire session on a fake clock. No frame history or large
    // fixture is retained. The final output arrives during drain.
    for (unsigned tick = 0; tick < session_ticks; ++tick) {
        const auto now = tick * frame_period;
        submit(run, tick, now);
        check(!idle(run, now + 1) && run.expected_id() == tick && run.pending() == 1,
              "session order or duplicate submission");
        if (tick + 1 == session_ticks) {
            check(idle(run, deadline) && !live::drained(run) && !idle(run, deadline + 1),
                  "session EOS transition");
        }
        check(run.output(pts(tick), tick % 60 == 0, now + frame_period, 1),
              "session output mismatch");
        wire.frame(tick, now, now + frame_period, "x", discard);
    }
    check(live::drained(run) && run.submitted() == session_ticks &&
          run.received() == session_ticks && run.peak_pending() == 1 &&
          run.drain_outputs() == 1 && !run.inputs().count && !run.outputs().count &&
          !run.measured_payload_bytes() && !run.measured().drawn && !run.warmup().drawn,
          "session consumed benchmark arrays or lost a frame");
    check_turnaround(run, 0, 0, 0, 0, 0);
    expect_failure(run, "session-outside-benchmark", deadline);
    check(!run.expired(deadline + 5 * frequency - 1) && run.expired(deadline + 5 * frequency),
          "session drain grace");
    rejects([&] { wire.frame(session_ticks, deadline, deadline + 1, "x", discard); });
    std::string trailer;
    wire.finish([&](std::string_view bytes) { trailer += bytes; });
    check(trailer == (pattern_rate == 120 ? "END1\x00\x07\x24\x20"sv : "END1\x00\x03\x92\x10"sv),
          "session count truncated");

    // At the highest admitted QPC frequency the next deadline and tick
    // products must remain exact, even after dropping almost all ticks.
    Progress late(max_qpc_frequency, session);
    const auto last = late.duration() - 1;
    submit(late, 0, live::due(late, 100'000), 100'000);
    check(late.request() && late.can_submit(last) && !late.can_submit(last + 1),
          "session clock overflow");
    check(!late.advance(last, [&](unsigned tick, unsigned slot) {
        check(tick == session_ticks - 1 && slot == 1, "session skipped final due tick");
        return last;
    }), "early session EOS");
    check(!late.output(pts(session_ticks - 1), false, last, 2) && late.output(0, true, last, 2) &&
          late.output(pts(session_ticks - 1), false, last, 2), "session reorder or gap");
    check(idle(late, late.duration()) && live::drained(late), "session drain failed");

    Progress crossed(frequency, session);
    check(crossed.request() &&
          display::poll_due(crossed, deadline - 1, 200, [&](auto cutoff) {
              check(cutoff == deadline + 200, "wrong acquisition deadline");
              return true;
          }, [] { return deadline + 200; }) == deadline &&
          idle(crossed, deadline) && !live::drained(crossed),
          "session acquisition escaped deadline");

    Progress full(frequency, session);
    for (unsigned i = 0; i < slots; ++i) submit(full, i, frame_period * i);
    for (unsigned i = 0; i < max_credits; ++i) check(full.request(), "session lost credit");
    check(!full.request() && !full.can_submit(deadline - 1) && !idle(full, deadline - 1) &&
          full.pending() == slots && full.peak_pending() == slots && idle(full, deadline),
          "session queue or credits unbounded");
}

void check_live_schedule() {
    Progress run(frequency);
    submit(run, 0, live::due(run, 505), 509);
    constexpr auto resumed = 510 / frame_period;
    submit(run, resumed, live::due(run, 510), 512);
    check(run.warmup().skipped == resumed - 1 && !live::drained(run), "late live start");
    check(run.output(0, true, 515, 10), "live first output");
    check(idle(run, live::due(run, end)) && !live::drained(run), "live pending at drain");
    check(run.output(pts(resumed), false, end + 1, 10) && live::drained(run), "live drain");
    Progress starved(frequency);
    check(starved.request() && idle(starved, live::due(starved, end)) &&
          !live::drained(starved), "empty live stream");
    check(live::microseconds(19'000'000'000'019, 10'000'000) == 1'900'000'000'001,
          "absolute QPC conversion overflow");
    check(live::microseconds(1, pattern_rate) == (pattern_rate == 120 ? 8'333 : 16'666),
          "QPC rounding");
    rejects([] { live::microseconds(1, 0); });
    rejects([] { live::microseconds(UINT64_MAX, pattern_rate); });
}

void check_live_annex_b() {
    using namespace std::string_view_literals;
    AnnexBMarkers markers;
    // Synthetic NAL prefixes and slice headers, not decodable pictures.
    const auto idr = "\0\0\1\x67\x4d\0\0\1\x68\x80\0\0\1\x65\xb8"sv;
    const auto p = "\0\0\0\1\x41\xc0"sv;
    const auto b = "\0\0\1\x41\xa0"sv;
    check(check_annex_b_sample(idr, true, markers, true) && markers.idr, "live first IDR");
    check(check_annex_b_sample(p, false, markers, true), "live P slice");
    check(!check_annex_b_sample(p, true, markers, true), "first P slice");
    check(!check_annex_b_sample(idr.substr(5), true, markers, true), "missing SPS");
    auto wrong = std::string(idr);
    wrong[4] = 100;
    check(!check_annex_b_sample(wrong, true, markers, true), "unexpected SPS profile");
    check(check_annex_b_sample(b, false, markers) && !check_annex_b_sample(b, false, markers, true),
          "B rejection limited to live mode");
    check(!check_annex_b_sample(std::string(p).append(b), false, markers, true), "later B slice");
    check(!live_slice("\x9c", false) && !live_slice("\xc0", true) &&
          !live_slice("\x80", false) && !live_slice("\0\0\1"sv, false),
          "B-only, P IDR or malformed slice");
}

void check_live_wire() {
    using namespace std::string_view_literals;
    std::string wire;
    const auto write = [&](std::string_view bytes) { wire.append(bytes); };
    live::Stream stream(share_preset);
    constexpr std::uint64_t time = 0x0102030405060708;
    rejects([&] { stream.finish(write); });
    rejects([&] { stream.frame(1, time, time, "x", write); });
    rejects([&] { stream.frame(0, time, time - 1, "x", write); });
    rejects([&] { stream.frame(0, time, time, "", write); });
    std::string large(live::max_payload + 1, 'a');
    rejects([&] { stream.frame(0, time, time, large, write); });
    check(wire.empty(), "invalid live record escaped");
    stream.frame(0, time, time + 1, "\x00\n\xff"sv, write);
    constexpr auto bitrate = pattern_rate == 120 ? "\x03\x93\x87\x00"sv : "\x00\x7a\x12\x00"sv;
    check(wire.substr(0, 8) == "SIO1\0\0\0\0"sv && wire.substr(8, 4) == bitrate &&
          wire.substr(12) == "\1\2\3\4\5\6\7\x08\1\2\3\4\5\6\7\x09"
                             "\0\0\0\3\x00\n\xff"sv, "live record layout");
    wire.clear();
    rejects([&] { stream.frame(0, time, time + 2, "x", write); });
    rejects([&] { stream.frame(1, time - 1, time + 2, "x", write); });
    rejects([&] { stream.frame(1, time, time, "x", write); });
    rejects([&] { stream.frame(live::tick_limit, time, time + 2, "x", write); });
    large.pop_back();
    stream.frame(live::tick_limit - 1, time + 2, time + 2, large, write);
    check(wire.size() == 32 + live::max_payload &&
          wire.substr(4, 4) == (pattern_rate == 120 ? "\0\0\x07\x07"sv : "\0\0\x03\x83"sv) &&
          wire.substr(8, 4) == bitrate &&
          wire.substr(28, 4) == "\0\x10\0\0"sv, "live gap and maximum payload");
    wire.clear();
    stream.finish(write);
    check(wire == "END1\0\0\0\2"sv, "actual AU count");

    live::Stream full(share_preset);
    for (unsigned i = 0; i < live::tick_limit; ++i) full.frame(i, i, i, "x", [](std::string_view) {});
    wire.clear();
    full.finish(write);
    check(wire == (pattern_rate == 120 ? "END1\0\0\7\x08"sv : "END1\0\0\3\x84"sv), "full trial count");
}

void check_live_writes() {
    int time = 0;
    const auto now = [&] { return time; };
    const auto wait = [&] { ++time; };
    std::string wire;
    live::write_all("record", 5, now, [&](std::string_view data) {
        if (!time) return 0u;
        wire.append(data.substr(0, 2));
        return 2u;
    }, wait);
    check(wire == "record" && time == 1, "partial pipe write");
    rejects([&] { live::write_all("x", 5, now, [](auto) { return 0u; }, wait); });
    check(time == 5, "blocked writer deadline");
    rejects([&] {
        live::write_all("record", 7, now, [&](auto) { ++time; return 1u; }, wait);
    });
    check(time == 7, "trickle reset deadline");
    rejects([&] {
        live::write_all("x", 10, now, [](auto) -> unsigned {
            throw std::runtime_error("broken pipe");
        }, wait);
    });
    check(time == 7, "disconnect retried");
}

} // namespace

int main() {
    check_desktop_trace();
    if constexpr (pattern_rate == 60 && !experimental) check_trace_budget();
    if constexpr (pattern_rate == 60) {
        check_cli();
        check_queue();
        check_payload_window();
        check_turnaround_boundaries();
        check_turnaround_ranks();
        check_invalid_times();
        check_failed_submission();
        check_limits();
        std::cout << "PASS synthetic encoder policy\n";
    } else {
        check(pts(0) == 0 && pts(1) == 83'333 && pts(2) == 166'666 && pts(3) == 250'000 &&
              pts(1800) == 150'000'000, "120 fps timestamps");
        rejects([] { live::Stream invalid(balanced); });
        rejects([] { live::Stream invalid(balanced, ShareDuration::session); });
        Progress run(frequency);
        for (unsigned tick = 0; tick < 1800; ++tick) {
            const auto time = tick * frame_period;
            submit(run, tick, time);
            check(run.output(pts(tick), tick % 60 == 0, time + 1, 1), "120 fps trial output");
        }
        check(idle(run, end) && live::drained(run) && run.received() == 1800 &&
              run.turnaround().count == 1200, "120 fps trial drain");
    }
    check_live_schedule();
    check_live_annex_b();
    check_live_wire();
    check_live_writes();
    check_display_scope();
    check_display_updates();
    check_conversion_deadline(ShareDuration::trial, 0);
    check_conversion_deadline(ShareDuration::trial, 1);
    check_conversion_deadline(ShareDuration::session, 1);
    check_idle_share(ShareDuration::trial);
    check_idle_share(ShareDuration::session);
    std::cout << "PASS local display policy (simulated)\n";
    check_share_displays();
    std::cout << "PASS dual display selection, inventory and " << pattern_width << "x"
              << pattern_height << " share dimensions (simulated)\n";
    check_share_policy();
    check_session_schedule();
    std::cout << "PASS " << session_ticks << "-tick display session limits and schedule (simulated)\n";
    std::cout << "PASS supervised display policy and pipe Stop (mocked)\n";
}
