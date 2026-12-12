#include "encode_policy.hpp"

#include <initializer_list>
#include <iostream>
#include <stdexcept>
#include <string_view>

namespace {

using namespace windows_video;
using namespace windows_video::sustained;

// 100 fake QPC units per frame so one-unit boundary errors are observable.
constexpr std::uint64_t frequency = 6'000;
constexpr std::uint64_t end = 15 * frequency;

void check(bool passed, const char* message) {
    if (!passed) throw std::runtime_error(message);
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
    };
    preset("Balanced", 8'000'000);
    preset("Low Latency", 5'000'000);
    preset("High Quality", 12'000'000);
    for (const auto* name : {"", "balanced", "Balanced ", "auto", "8000000"}) {
        check(mode({"exe", "--sustained", "1", "--preset", name}) == EncodeMode::invalid,
              "invalid preset");
    }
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

} // namespace

int main() {
    check_cli();
    check_queue();
    check_payload_window();
    check_turnaround_boundaries();
    check_invalid_times();
    check_turnaround_ranks();
    check_failed_submission();
    check_limits();
    std::cout << "PASS synthetic encoder policy\n";
}
