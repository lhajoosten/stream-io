#[path = "support/hour.rs"]
mod hour;
mod support;

#[test]
#[ignore = "full-hour simulations are resource intensive; run explicitly"]
fn packaged_hours_at_both_bitrates() {
    for bitrate in [60, 120] {
        hour::run(bitrate);
    }
}
