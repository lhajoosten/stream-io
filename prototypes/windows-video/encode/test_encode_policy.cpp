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

void check_cli() {
    const auto mode = [](std::initializer_list<const char*> args) {
        std::uint32_t index = 0;
        return parse_encode_mode(static_cast<int>(args.size()), args.begin(), index);
    };
    check(mode({"exe", "--list-adapters"}) == EncodeMode::list, "list");
    check(mode({"exe", "--probe", "0"}) == EncodeMode::probe, "probe");
    check(mode({"exe", "--adapter", "4294967295"}) == EncodeMode::smoke, "smoke");
    check(mode({"exe", "--adapter", "1", "--output", "file"}) == EncodeMode::smoke, "save");
    check(mode({"exe", "--sustained", "1"}) == EncodeMode::paced, "paced");
    check(mode({"exe", "--sustained", "1", "--output", "file"}) == EncodeMode::invalid,
          "sustained fixture");
    check(mode({"exe", "--sustained", "4294967296"}) == EncodeMode::invalid, "overflow");
    check(mode({"exe", "--sustained"}) == EncodeMode::invalid, "missing index");
    check(mode({"exe", "--adapter", "1", "--output", ""}) == EncodeMode::invalid, "empty path");
}

void submit(Progress& run, unsigned id, std::uint64_t now) {
    check(run.request(), "unexpected credit overflow");
    bool called = false;
    check(!run.advance(now, [&](unsigned tick, unsigned slot) {
        check(!called && tick == id && slot == run.submitted() % slots, "wrong submission");
        called = true;
        return now;
    }), "early EOS");
    check(called, "missed eligible tick");
}

bool idle(Progress& run, std::uint64_t now) {
    return run.advance(now, [](unsigned, unsigned) -> std::uint64_t {
        throw std::runtime_error("submitted without capacity or outside schedule");
    });
}

void check_queue() {
    Progress run(frequency);
    check(!idle(run, 0), "unrequested input");
    for (unsigned i = 0; i < slots; ++i) submit(run, i, 100 * i);
    check(run.request() && !idle(run, 500) && run.peak_pending() == 4, "queue full");
    check(!run.output(pts(1), false, 500), "reordered output");
    check(!run.output(pts(4), false, 500), "unsubmitted output");
    check(run.output(0, true, 500), "first output");
    check(!run.output(0, true, 500) && run.pending() == 3, "duplicate output");
    check(!run.advance(500, [](unsigned tick, unsigned slot) {
        check(tick == 5 && slot == 0, "did not skip late tick or recycle slot");
        return 500;
    }), "EOS on queue release");
    check(run.warmup().skipped == 1 && run.pending() == 4, "queue accounting");
    check(idle(run, end) && !idle(run, end + 1), "EOS transition");
    check(run.request() && !idle(run, end + 2), "post-EOS request");
    expect_failure(run, "incomplete-drain");
    for (const auto i : {1, 2, 3, 5}) {
        check(run.output(pts(i), false, end + 2), "drain sample");
    }
    check(run.drain_outputs() == 4 && run.measured().skipped == 600, "drain accounting");
    expect_failure(run, "sustained-submission-count", end + 2);

    Progress stalled(frequency);
    for (unsigned i = 0; i < max_credits; ++i) check(stalled.request(), "early overflow");
    check(!stalled.request() && stalled.peak_credits() == max_credits, "unbounded credits");
    check(idle(stalled, end), "missing EOS on starvation");
    check(!stalled.expired(20 * frequency - 1), "early deadline");
    expect_failure(stalled, "sustained-timeout", 20 * frequency);
}

void check_late_pre_eos() {
    Progress run(frequency);
    submit(run, 299, 29'900);
    check(run.output(pts(299), true, 30'000), "late warmup output");
    submit(run, 899, end - 100);
    check(run.output(pts(899), false, end), "late pre-EOS output");
    check(idle(run, end + 1), "late EOS");
    check(run.received() == 2 && run.drain_outputs() == 0 && run.outputs().count == 0,
          "out-of-window outputs contributed to measured cadence");
}

void check_failed_submission() {
    Progress run(frequency);
    check(run.request(), "initial credit");
    bool failed = false;
    try {
        run.advance(0, [](unsigned, unsigned) -> std::uint64_t {
            throw std::runtime_error("mock ProcessInput error");
        });
    } catch (const std::runtime_error&) {
        failed = true;
    }
    check(failed && !run.pending() && !run.submitted(), "failed input counted");
    check(!run.output(0, true, 0), "failed input became eligible");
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
        check(run.output(pts(id), run.received() % idr_interval == 0, validated), "output");
    }
    if (!run.draining()) check(idle(run, end), "on-time EOS");
    return run;
}

void check_limits() {
    const auto none = [](unsigned) { return false; };
    const auto exact = simulate(none);
    check(!exact.failure(end) && exact.received() == 900 && exact.submitted() == 900,
          "expected complete run");
    for (unsigned i = 0; i < measured_seconds; ++i) {
        check(exact.inputs().bins[i] == 60 && exact.outputs().bins[i] == 60, "wrong bins");
    }
    check(pts(0) == 0 && pts(1) == 166666 && pts(2) == 333333 && pts(900) == 150000000,
          "PTS rounding");
    const auto delayed = simulate(none, 100);
    check(!delayed.failure(end) && delayed.outputs().count == 599 &&
          delayed.drain_outputs() == 1 && delayed.outputs().bins[0] == 59, "phase leak");
    expect_failure(simulate(none, 0, 61), "sustained-idr-interval");

    const auto skip12 = [](unsigned i) { return i >= 300 && i % 50 == 0; };
    const auto at_limit = simulate(skip12);
    check(!at_limit.failure(end) && at_limit.measured().skipped == 12, "drop limit");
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
    check_late_pre_eos();
    check_failed_submission();
    check_limits();
    std::cout << "PASS synthetic encoder policy\n";
}
