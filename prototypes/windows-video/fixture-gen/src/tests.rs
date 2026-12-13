use std::collections::VecDeque;

use super::*;
use crate::contract::{fixture_index, validate_frames, validate_timing};

const TRACE: &str = "[trace_headers] 62 frame_mbs_only_flag 1 = 1\n\
    [trace_headers] 107 num_units_in_tick 00000001 = 1\n\
    [trace_headers] 139 time_scale 01111000 = 120\n\
    [trace_headers] 171 fixed_frame_rate_flag 1 = 1\n";
const QHD_TRACE: &str = "[trace_headers] 50 pic_width_in_mbs_minus1 00000001 = 159\n\
    [trace_headers] 51 pic_height_in_map_units_minus1 00000001 = 89\n\
    [trace_headers] 55 frame_cropping_flag 0 = 0\n";

fn packets() -> Vec<Value> {
    (0..FRAME_COUNT)
        .map(|tick| {
            json!({"pos": (tick * 5).to_string(), "size": "5",
                          "flags": if tick == 0 { "K_" } else { "__" }})
        })
        .collect()
}

fn frames(profile: Profile) -> Vec<Value> {
    let attributes = profile.video();
    (0..FRAME_COUNT)
        .map(|tick| {
            json!({"width": attributes["width"], "height": attributes["height"],
                          "key_frame": usize::from(tick == 0),
                          "pict_type": if tick == 0 { "I" } else { "P" }})
        })
        .collect()
}

#[test]
fn requires_progressive_fixed_60hz_vui() {
    validate_timing(TRACE.as_bytes(), Profile::Baseline).unwrap();
    for (field, replacement) in [
        ("= 120", "= 119"),
        ("num_units_in_tick", "unknown"),
        ("frame_mbs_only_flag 1 = 1", "frame_mbs_only_flag 0 = 0"),
    ] {
        assert!(
            validate_timing(
                TRACE.replace(field, replacement).as_bytes(),
                Profile::Baseline
            )
            .unwrap_err()
            .to_string()
            .contains("timing field")
        );
    }
    let inconsistent = format!("{TRACE}frame_mbs_only_flag 1 = 0\n");
    assert!(validate_timing(inconsistent.as_bytes(), Profile::Baseline).is_err());
}

#[test]
fn exact_v1_index_and_integer_pts() {
    let index = fixture_index(&packets(), 300, Profile::Baseline).unwrap();
    let lines: Vec<_> = index.lines().collect();
    assert_eq!(
        &lines[..3],
        [
            "stream-io-fixture-index,1",
            "run_id,stream_epoch,qpc_frequency,pattern_start_qpc",
            "synthetic-60,0,60,1",
        ],
    );
    assert_eq!(lines[4], "1,0,5,1,1,1,0");
    assert_eq!(lines[5], "2,5,5,2,2,2,166666");
    assert_eq!(lines[63], "60,295,5,60,60,60,9833333");
    let timestamps: Vec<u64> = lines[4..]
        .iter()
        .map(|line| line.rsplit_once(',').unwrap().1.parse().unwrap())
        .collect();
    assert!(timestamps.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn rejects_bad_count_offsets_lengths_and_keyframes() {
    assert!(
        fixture_index(&packets()[..59], 300, Profile::Baseline)
            .unwrap_err()
            .to_string()
            .contains("exactly 60")
    );
    for (tick, field, invalid) in [
        (1, "pos", "6"),
        (59, "size", "6"),
        (1, "size", "0"),
        (0, "flags", "__"),
        (1, "flags", "K_"),
        (1, "pos", "N/A"),
    ] {
        let mut packets = packets();
        packets[tick][field] = json!(invalid);
        assert!(
            fixture_index(&packets, 300, Profile::Baseline).is_err(),
            "{field}={invalid}"
        );
    }
    assert!(
        fixture_index(&packets(), 301, Profile::Baseline)
            .unwrap_err()
            .to_string()
            .contains("cover")
    );
}

#[test]
fn rejects_wrong_frame_count_b_frames_and_dimensions() {
    let valid = frames(Profile::Baseline);
    validate_frames(&valid, Profile::Baseline).unwrap();
    assert!(
        validate_frames(&valid[..59], Profile::Baseline)
            .unwrap_err()
            .to_string()
            .contains("exactly 60")
    );
    for (field, invalid) in [
        ("pict_type", json!("B")),
        ("width", json!(1280)),
        ("key_frame", json!(1)),
    ] {
        let mut changed = valid.clone();
        changed[59][field] = invalid;
        assert!(
            validate_frames(&changed, Profile::Baseline)
                .unwrap_err()
                .to_string()
                .contains("tick 59")
        );
    }
}

#[test]
fn inspection_requires_software_decode_and_accepts_exact_metadata() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join(Profile::Baseline.stream_name());
    fs::write(&path, [b'x'; 300]).unwrap();
    let mut mocked = VecDeque::from([
        serde_json::to_vec(&json!({"streams": [Profile::Baseline.video()], "packets": packets()}))
            .unwrap(),
        serde_json::to_vec(&json!({"frames": frames(Profile::Baseline)})).unwrap(),
        TRACE.as_bytes().to_vec(),
        Vec::new(),
    ]);
    let mut calls = Vec::new();
    let index = inspect_stream(
        &path,
        Path::new("ffprobe"),
        Path::new("ffmpeg"),
        Profile::Baseline,
        |command, trace| {
            calls.push((command, trace));
            Ok(mocked.pop_front().unwrap())
        },
    )
    .unwrap();
    assert_eq!(
        index,
        fixture_index(&packets(), 300, Profile::Baseline).unwrap()
    );
    assert!(mocked.is_empty());
    assert_eq!(
        calls.iter().map(|(_, trace)| *trace).collect::<Vec<_>>(),
        [false, false, true, false]
    );
    let command = &calls.last().unwrap().0;
    assert_eq!(command.get_program(), "ffmpeg");
    let args: Vec<_> = command.get_args().collect();
    for required in [
        "-xerror",
        "-err_detect",
        "explode",
        "-hwaccel",
        "none",
        "null",
    ] {
        assert!(args.contains(&OsStr::new(required)));
    }
}

fn write_test_manifest(folder: &Path, profile: Profile) {
    let mut manifest = describe_pair(folder, profile).unwrap();
    manifest["tools"] = json!({
        "ffmpeg": {"version": "example", "sha256": "a".repeat(64)},
        "ffprobe": {"version": "example", "sha256": "b".repeat(64)},
        "pattern_sha256": "c".repeat(64),
    });
    write_manifest(&folder.join(MANIFEST_NAME), &manifest).unwrap();
}

fn write_test_pair(folder: &Path, profile: Profile) {
    fs::write(folder.join(profile.index_name()), b"index").unwrap();
    fs::write(folder.join(profile.stream_name()), b"stream").unwrap();
}

#[test]
fn rejects_unmatched_hash_before_any_decoder() {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path();
    write_test_pair(folder, Profile::Baseline);
    write_test_manifest(folder, Profile::Baseline);
    fs::write(folder.join(Profile::Baseline.stream_name()), b"tamper").unwrap();
    let missing = folder.join("never execute");
    let tools = Tools {
        ffmpeg: missing.clone(),
        ffprobe: missing.clone(),
        checker: missing,
    };
    assert!(
        verify(folder, &tools, Profile::Baseline)
            .unwrap_err()
            .to_string()
            .contains("does not match")
    );
}

#[test]
fn qhd_has_separate_identity_and_requires_exact_coded_geometry() {
    let index = fixture_index(&packets(), 300, Profile::Qhd).unwrap();
    let lines: Vec<_> = index.lines().collect();
    assert_eq!(lines[0], "stream-io-fixture-index,1");
    assert_eq!(lines[2], "synthetic-1440p60,0,60,1");
    assert_eq!(lines[63], "60,295,5,60,60,60,9833333");
    let trace = format!("{TRACE}{QHD_TRACE}");
    validate_timing(trace.as_bytes(), Profile::Qhd).unwrap();
    for invalid in [
        TRACE.to_string(),
        trace.replace("= 159", "= 119"),
        trace.replace("= 89", "= 67"),
        trace.replace("frame_cropping_flag 0 = 0", "frame_cropping_flag 1 = 1"),
    ] {
        assert!(validate_timing(invalid.as_bytes(), Profile::Qhd).is_err());
    }
}

#[test]
fn each_profile_rejects_the_other_profiles_manifest_and_frames() {
    for (trusted, wrong) in [
        (Profile::Baseline, Profile::Qhd),
        (Profile::Qhd, Profile::Baseline),
    ] {
        assert!(
            validate_frames(&frames(wrong), trusted)
                .unwrap_err()
                .to_string()
                .contains("unexpected decoded picture")
        );
        let temp = tempfile::tempdir().unwrap();
        write_test_pair(temp.path(), trusted);
        write_test_pair(temp.path(), wrong);
        write_test_manifest(temp.path(), wrong);
        let missing = temp.path().join("never execute");
        let tools = Tools {
            ffmpeg: missing.clone(),
            ffprobe: missing.clone(),
            checker: missing,
        };
        assert!(
            verify(temp.path(), &tools, trusted)
                .unwrap_err()
                .to_string()
                .contains("does not match")
        );
    }
}

#[test]
fn generate_wont_reuse_destination() {
    let temp = tempfile::tempdir().unwrap();
    let sentinel = temp.path().join("existing.txt");
    fs::write(&sentinel, b"retain").unwrap();
    let missing = temp.path().join("never execute");
    let tools = Tools {
        ffmpeg: missing.clone(),
        ffprobe: missing.clone(),
        checker: missing.clone(),
    };
    assert!(
        generate(temp.path(), &tools, &missing, Profile::Baseline)
            .unwrap_err()
            .to_string()
            .contains("must not already exist")
    );
    assert_eq!(fs::read(sentinel).unwrap(), b"retain");
}
