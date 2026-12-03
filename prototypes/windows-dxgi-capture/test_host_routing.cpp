#include "host_routing.hpp"

#include <cstdio>
#include <cstdlib>

namespace {

void require(bool condition, const char* reason) {
    if (!condition) {
        std::fprintf(stderr, "host routing test failed: %s\n", reason);
        std::exit(1);
    }
}

bool stage_is(const char* actual, std::string_view expected) {
    return actual && std::string_view(actual) == expected;
}

} // namespace

int main() {
    using namespace host_routing;
    Expected expected{};
    require(parse_expected("0x012a", "FeDcBa98:00c0fF12", expected), "parse distinct unsigned fields");
    require(expected.device == 0x012a && expected.luid.high == 0xfedcba98 &&
            expected.luid.low == 0x00c0ff12, "exact unsigned parse");
    require(!parse_expected("012A", "FEDCBA98:00C0FF12", expected), "require PCI prefix");
    require(!parse_expected("0x0012A", "FEDCBA98:00C0FF12", expected), "require PCI field width");
    require(!parse_expected("0x0g2A", "FEDCBA98:00C0FF12", expected), "reject nonhex PCI digit");
    require(!parse_expected("0x012A", "FEDCBA98-00C0FF12", expected), "require LUID separator");
    require(!parse_expected("0x012A", "EDCBA98:00C0FF12", expected), "require full LUID");
    require(!parse_expected("0x012A", "FEDCBA98:+0C0FF12", expected), "reject signs");

    Adapter adapter{nvidia_vendor, expected.device, expected.luid, false};
    require(adapter_rejection(adapter, expected) == nullptr, "NVIDIA identity matches");
    adapter.software = true;
    require(stage_is(adapter_rejection(adapter, expected), "software-adapter"), "reject software");
    adapter.software = false;
    adapter.vendor = 0x1002;
    require(stage_is(adapter_rejection(adapter, expected), "host-vendor-not-nvidia"), "reject other vendor");
    adapter.vendor = nvidia_vendor;
    ++adapter.device;
    require(stage_is(adapter_rejection(adapter, expected), "host-device-mismatch"), "reject mismatched device");
    adapter.device = expected.device;
    ++adapter.luid.high;
    require(stage_is(adapter_rejection(adapter, expected), "host-luid-mismatch"), "reject LUID high mismatch");
    adapter.luid = expected.luid;
    ++adapter.luid.low;
    require(stage_is(adapter_rejection(adapter, expected), "host-luid-mismatch"), "reject LUID low mismatch");

    require(output_rejection(true, true, true) == nullptr, "valid attached output");
    require(stage_is(output_rejection(false, true, true), "output-detached"), "reject detached output");
    require(stage_is(output_rejection(true, false, true), "host-output-empty"), "reject empty bounds");
    require(stage_is(output_rejection(true, true, false), "host-topology-changed"), "reject stale factory");
    std::puts("host routing: strict identity and output vectors passed (synthetic metadata only)");
}
