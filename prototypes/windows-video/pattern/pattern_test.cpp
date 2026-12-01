#include "pattern.hpp"

#include <array>
#include <iostream>
#include <limits>
#include <stdexcept>

namespace {

using windows_video::PatternFrame;
using windows_video::PatternSchedule;

void check(bool passed, const char* message) {
    if (!passed) {
        throw std::runtime_error(message);
    }
}

template <typename Test>
void check_invalid(Test test) {
    try {
        test();
    } catch (const std::invalid_argument&) {
        return;
    }
    throw std::runtime_error("invalid input was accepted");
}

void check_exact_schedule() {
    constexpr std::uint64_t frequency = 10'000'003;
    PatternSchedule schedule(frequency, 5, 10);
    std::uint32_t drawn = 0;
    const auto draw = [&](std::uint32_t tick) {
        check(tick == drawn, "draw order at exact deadline");
        ++drawn;
    };
    for (std::uint32_t tick = 0; tick < 900; ++tick) {
        const auto deadline = schedule.next_deadline();
        check(deadline * 60 >= tick * frequency, "deadline rounded too early");
        if (deadline != 0) {
            check((deadline - 1) * 60 < tick * frequency, "deadline rounded too late");
            schedule.advance(deadline - 1, draw);
            check(drawn == tick, "tick fired before deadline");
        }
        schedule.advance(deadline, draw);
        schedule.advance(deadline, draw);
        check(drawn == tick + 1, "deadline did not draw exactly once");
    }
    check(schedule.next_deadline() == 15 * frequency, "run end drifted");
    schedule.advance(schedule.duration(), draw);
    check(drawn == 900 && schedule.warmup().drawn == 300 && schedule.measured().drawn == 600,
          "fixed warmup and measured tick count");
    check(schedule.warmup().skipped == 0 && schedule.measured().skipped == 0,
          "exact deadlines were marked skipped");
}

void check_late_schedule() {
    PatternSchedule schedule(1000, 5, 10);
    constexpr std::array<std::uint32_t, 3> due = {0, 298, 301};
    std::size_t calls = 0;
    const auto draw = [&](std::uint32_t tick) {
        check(calls < due.size() && tick == due[calls], "late tick caught up or drew wrong frame");
        ++calls;
    };
    schedule.advance(0, draw);
    schedule.advance(4980, draw);
    schedule.advance(5030, draw);
    schedule.advance(5030, draw);
    check(schedule.warmup().drawn == 2 && schedule.warmup().skipped == 298,
          "skips straddling warmup boundary");
    check(schedule.measured().drawn == 1 && schedule.measured().skipped == 1,
          "measured skips after warmup");
    schedule.advance(std::numeric_limits<std::uint64_t>::max(), draw);
    schedule.advance(schedule.duration(), draw);
    check(calls == due.size() && schedule.measured().skipped == 599,
          "late wake marked all remaining ticks skipped once");

    PatternSchedule smoke(windows_video::max_qpc_frequency, 0, 1);
    bool failed = false;
    try {
        smoke.advance(0, [](std::uint32_t) { throw std::runtime_error("draw failed"); });
    } catch (const std::runtime_error&) {
        failed = true;
    }
    check(failed && smoke.measured().drawn == 0, "failed draw was swallowed or counted");
    const auto last_tick = smoke.duration() - 1;
    smoke.advance(last_tick, [](std::uint32_t tick) { check(tick == 59, "wrong final tick"); });
    smoke.advance(smoke.duration(), [](std::uint32_t) { check(false, "tick at run end"); });
    check(smoke.measured().drawn == 1 && smoke.measured().skipped == 59,
          "zero warmup or upper frequency limit");
}

void check_pattern() {
    PatternFrame frame(320, 180);
    const auto pixel = [&](int x, int y) { return frame.pixels()[y * frame.width() + x]; };
    constexpr std::array<std::uint32_t, 8> colors = {
        0xffffff, 0xffff00, 0x00ffff, 0x00ff00, 0xff00ff, 0xff0000, 0x0000ff, 0x000000,
    };
    for (int i = 0; i < 8; ++i) {
        check(pixel(40 * i + 20, 0) == colors[static_cast<std::size_t>(i)], "bar colors");
    }
    check(pixel(0, 135) == 0 && pixel(2, 137) == 0xffffff, "rectangle starts at x=0");
    check(pixel(227, 60) == 0xffffff, "counter zero top segment");
    frame.draw(1);
    check(pixel(0, 135) == 0xffffff && pixel(16, 135) == 0 && pixel(18, 137) == 0xffffff,
          "rectangle advanced 16 pixels and restored background");
    check(pixel(227, 60) == 0 && pixel(242, 65) == 0xffffff, "counter one segments");
    frame.draw(2);
    check(pixel(227, 75) == 0xffffff, "counter two middle segment");
    frame.draw(19);
    check(pixel(305, 135) == 0 && pixel(308, 137) == 0xffffff && pixel(0, 137) == 0xffffff &&
              pixel(0, 135) == 0,
          "rectangle continued across the right edge");
    frame.draw(20);
    check(pixel(0, 135) == 0 && pixel(308, 137) == 0, "rectangle wrapped and restored right edge");

    PatternFrame fresh(320, 180);
    fresh.draw(20);
    check(std::equal(frame.pixels(), frame.pixels() + 320 * 180, fresh.pixels()),
          "same tick depends on preceding draws");

    PatternFrame fullscreen(1920, 1080);
    fullscreen.draw(120);
    check(fullscreen.pixels()[810 * 1920] == 0 &&
              fullscreen.pixels()[816 * 1920 + 6] == 0xffffff,
          "fullscreen motion wrapped at tick 120");
}

} // namespace

int main() {
    try {
        check_exact_schedule();
        check_late_schedule();
        check_pattern();
        check_invalid([] { PatternSchedule schedule(59, 5, 10); });
        check_invalid([] { PatternSchedule schedule(windows_video::max_qpc_frequency + 1, 5, 10); });
        check_invalid([] { PatternSchedule schedule(1000, 0, 0); });
        check_invalid([] { PatternSchedule schedule(1000, std::numeric_limits<unsigned>::max(), 1); });
        check_invalid([] { PatternSchedule schedule(1000, 0, 16); });
        check_invalid([] { PatternFrame frame(0, 180); });
        check_invalid([] { PatternFrame frame(320, 1081); });
        std::cout << "pattern and scheduler checks passed\n";
        return 0;
    } catch (const std::exception& error) {
        std::cerr << "check failed: " << error.what() << '\n';
        return 1;
    }
}
