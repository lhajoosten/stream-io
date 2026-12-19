use std::fmt::Write as _;
use std::fs::{File, symlink_metadata};
use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::Result;
use crate::process::run_tool;

pub(crate) const FRAME_COUNT: usize = 60;
pub(crate) const MAX_STREAM_BYTES: u64 = 32 * 1024 * 1024;
const MAX_INDEX_BYTES: u64 = 256 * 1024;
pub(crate) const MAX_MANIFEST_BYTES: u64 = 16 * 1024;
pub(crate) const MANIFEST_NAME: &str = "manifest.json";
const RATE: usize = 60;
const ORIGIN: usize = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Profile {
    Baseline,
    Qhd,
}

impl Profile {
    fn run_id(self) -> &'static str {
        match self {
            Self::Baseline => "synthetic-60",
            Self::Qhd => "synthetic-1440p60",
        }
    }

    pub(crate) fn stream_name(self) -> String {
        format!("{}.h264", self.run_id())
    }

    pub(crate) fn index_name(self) -> String {
        format!("{}.csv", self.run_id())
    }

    fn width(self) -> u64 {
        match self {
            Self::Baseline => 1920,
            Self::Qhd => 2560,
        }
    }

    fn height(self) -> u64 {
        match self {
            Self::Baseline => 1080,
            Self::Qhd => 1440,
        }
    }

    pub(crate) fn level(self) -> u64 {
        match self {
            Self::Baseline => 42,
            Self::Qhd => 51,
        }
    }

    pub(crate) fn video(self) -> Value {
        json!({
            "codec_name": "h264", "profile": "Main", "level": self.level(),
            "width": self.width(), "height": self.height(), "pix_fmt": "yuv420p",
            "has_b_frames": 0, "color_space": "bt709", "color_range": "tv",
            "color_transfer": "bt709", "color_primaries": "bt709",
        })
    }

    fn identity(self) -> (&'static str, &'static str) {
        match self {
            Self::Baseline => (
                "stream-io-synthetic-h264-v1",
                "synthetic PatternFrame, never desktop capture",
            ),
            Self::Qhd => (
                "stream-io-synthetic-h264-1440p-v1",
                "synthetic 1920x1080 PatternFrame upscaled to 2560x1440, never desktop capture",
            ),
        }
    }
}

pub(crate) fn bounded_file(path: &Path, maximum: u64) -> Result<u64> {
    let name = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy();
    let metadata = symlink_metadata(path).ok();
    let Some(metadata) = metadata.filter(|metadata| metadata.is_file()) else {
        return Err(format!("expected regular file: {name}").into());
    };
    let size = metadata.len();
    if !(1..=maximum).contains(&size) {
        return Err(format!("{name} must be 1..{maximum} bytes").into());
    }
    Ok(size)
}

pub(crate) fn sha256(path: &Path) -> Result<String> {
    let mut digest = Sha256::new();
    io::copy(&mut File::open(path)?, &mut digest)?;
    Ok(format!("{:x}", digest.finalize()))
}

fn integer(value: &Value) -> Option<u64> {
    if let Some(number) = value.as_u64() {
        return Some(number);
    }
    value.as_str()?.trim().parse().ok()
}

pub(crate) fn fixture_index(
    packets: &[Value],
    stream_size: u64,
    profile: Profile,
) -> Result<String> {
    if packets.len() != FRAME_COUNT {
        return Err(format!("expected exactly {FRAME_COUNT} access units").into());
    }
    let mut lines = format!(
        "stream-io-fixture-index,1\nrun_id,stream_epoch,qpc_frequency,pattern_start_qpc\n{},0,{RATE},{ORIGIN}\nframe_id,byte_offset,byte_length,acquire_start_qpc,acquire_return_qpc,source_update_qpc,pts_100ns\n",
        profile.run_id(),
    );
    let mut offset = 0;
    for (tick, packet) in packets.iter().enumerate() {
        let (Some(position), Some(length), Some(flags)) = (
            integer(&packet["pos"]),
            integer(&packet["size"]),
            packet["flags"].as_str(),
        ) else {
            return Err("invalid ffprobe packet metadata".into());
        };
        if position != offset || length == 0 || length > stream_size.saturating_sub(position) {
            return Err(format!("invalid or discontinuous access unit at tick {tick}").into());
        }
        if flags.contains('K') != (tick == 0) {
            return Err(format!("unexpected keyframe flag at tick {tick}").into());
        }
        let qpc = ORIGIN + tick;
        let pts = tick * 10_000_000 / RATE;
        writeln!(
            lines,
            "{},{offset},{length},{qpc},{qpc},{qpc},{pts}",
            tick + 1
        )?;
        offset += length;
    }
    if offset != stream_size {
        return Err("access units do not cover the Annex B stream".into());
    }
    Ok(lines)
}

pub(crate) fn validate_frames(frames: &[Value], profile: Profile) -> Result<()> {
    if frames.len() != FRAME_COUNT {
        return Err(
            format!("software decoder did not produce exactly {FRAME_COUNT} frames").into(),
        );
    }
    for (tick, frame) in frames.iter().enumerate() {
        let (key, picture) = if tick == 0 { (1, "I") } else { (0, "P") };
        if frame["width"] != profile.width()
            || frame["height"] != profile.height()
            || frame["key_frame"] != key
            || frame["pict_type"] != picture
        {
            return Err(format!("unexpected decoded picture at tick {tick}: {frame}").into());
        }
    }
    Ok(())
}

pub(crate) fn validate_timing(trace: &[u8], profile: Profile) -> Result<()> {
    // Read the progressive SPS VUI because the raw demuxer can guess frame rates.
    let mut fields = vec![
        ("frame_mbs_only_flag", 1),
        ("num_units_in_tick", 1),
        ("time_scale", 120),
        ("fixed_frame_rate_flag", 1),
    ];
    if profile == Profile::Qhd {
        fields.extend([
            ("pic_width_in_mbs_minus1", 159),
            ("pic_height_in_map_units_minus1", 89),
            ("frame_cropping_flag", 0),
        ]);
    }
    let trace = String::from_utf8_lossy(trace);
    for (field, expected) in fields {
        let mut found = false;
        for line in trace.lines() {
            let mut columns = line.split_ascii_whitespace();
            if columns.find(|column| *column == field).is_none() {
                continue;
            }
            let (Some(bits), Some("="), Some(value)) =
                (columns.next(), columns.next(), columns.next())
            else {
                continue;
            };
            if !bits.bytes().all(|bit| matches!(bit, b'0' | b'1')) {
                continue;
            }
            let digits: String = value.chars().take_while(char::is_ascii_digit).collect();
            if digits.is_empty() {
                continue;
            }
            if digits.parse::<u64>().ok() != Some(expected) {
                return Err(format!("unexpected coded 60 Hz timing field: {field}").into());
            }
            found = true;
        }
        if !found {
            return Err(format!("unexpected coded 60 Hz timing field: {field}").into());
        }
    }
    Ok(())
}

fn probe(ffprobe: &Path, path: &Path) -> Command {
    let mut command = Command::new(ffprobe);
    command
        .stdin(Stdio::null())
        .args(["-v", "error", "-f", "h264", "-i"])
        .arg(path)
        .args(["-select_streams", "v:0", "-of", "json"]);
    command
}

pub(crate) fn inspect_stream(
    path: &Path,
    ffprobe: &Path,
    ffmpeg: &Path,
    profile: Profile,
    mut run: impl FnMut(Command, bool) -> Result<Vec<u8>>,
) -> Result<String> {
    let size = bounded_file(path, MAX_STREAM_BYTES)?;
    let index = inspect_packets(path, ffprobe, profile, size, &mut run)?;

    let mut command = probe(ffprobe, path);
    command.args([
        "-err_detect",
        "explode",
        "-show_frames",
        "-show_entries",
        "frame=width,height,key_frame,pict_type",
    ]);
    let output: Value = serde_json::from_slice(&run(command, false)?)?;
    validate_frames(
        output["frames"].as_array().map_or(&[][..], Vec::as_slice),
        profile,
    )?;

    let mut command = Command::new(ffmpeg);
    command
        .stdin(Stdio::null())
        .args(["-nostdin", "-v", "info", "-xerror", "-f", "h264", "-i"])
        .arg(path)
        .args([
            "-map",
            "0:v:0",
            "-c:v",
            "copy",
            "-bsf:v",
            "trace_headers",
            "-f",
            "null",
            "-",
        ]);
    validate_timing(&run(command, true)?, profile)?;

    // Decode the entire stream in software without retaining pixels.
    let mut command = Command::new(ffmpeg);
    command
        .stdin(Stdio::null())
        .args([
            "-nostdin",
            "-v",
            "error",
            "-xerror",
            "-err_detect",
            "explode",
            "-hwaccel",
            "none",
            "-c:v",
            "h264",
            "-threads",
            "1",
            "-f",
            "h264",
            "-i",
        ])
        .arg(path)
        .args(["-map", "0:v:0", "-f", "null", "-"]);
    run(command, false)?;
    Ok(index)
}

fn inspect_packets(
    path: &Path,
    ffprobe: &Path,
    profile: Profile,
    size: u64,
    run: &mut impl FnMut(Command, bool) -> Result<Vec<u8>>,
) -> Result<String> {
    let video = profile.video();
    let fields = "codec_name,profile,level,width,height,pix_fmt,has_b_frames,color_space,color_range,color_transfer,color_primaries";
    let mut command = probe(ffprobe, path);
    command.args([
        "-read_intervals",
        "%+#61",
        "-show_streams",
        "-show_packets",
        "-show_entries",
        &format!("stream={fields}:packet=pos,size,flags"),
    ]);
    let output: Value = serde_json::from_slice(&run(command, false)?)?;
    let streams = output["streams"].as_array().map_or(&[][..], Vec::as_slice);
    if streams.len() != 1
        || video
            .as_object()
            .unwrap()
            .iter()
            .any(|(key, value)| streams[0][key] != *value)
    {
        return Err(format!("unexpected H.264 stream attributes: {streams:?}").into());
    }
    let packets = output["packets"].as_array().map_or(&[][..], Vec::as_slice);
    fixture_index(packets, size, profile)
}

pub(crate) fn describe_pair(folder: &Path, profile: Profile) -> Result<Value> {
    let (schema, source) = profile.identity();
    let stream = folder.join(profile.stream_name());
    let index = folder.join(profile.index_name());
    Ok(json!({
        "schema": schema, "source": source, "frame_count": FRAME_COUNT,
        "video": profile.video(),
        "encoded_fps": RATE,
        "clock": {"kind": "synthetic", "ticks_per_second": RATE, "origin": ORIGIN},
        "stream": {
            "name": profile.stream_name(),
            "bytes": bounded_file(&stream, MAX_STREAM_BYTES)?,
            "sha256": sha256(&stream)?,
        },
        "index": {
            "name": profile.index_name(),
            "bytes": bounded_file(&index, MAX_INDEX_BYTES)?,
            "sha256": sha256(&index)?,
        },
    }))
}

fn valid_digest(value: &Value) -> bool {
    value.as_str().is_some_and(|digest| {
        digest.len() == 64
            && digest
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })
}

pub(crate) fn verify_manifest(folder: &Path, profile: Profile) -> Result<Value> {
    let manifest = read_manifest(folder)?;
    let proof = describe_pair(folder, profile)?;
    let proof_fields = proof.as_object().unwrap();
    let Some(fields) = manifest.as_object() else {
        return Err("invalid manifest fields".into());
    };
    if fields.len() != proof_fields.len() + 1
        || !fields.contains_key("tools")
        || proof_fields.keys().any(|key| !fields.contains_key(key))
    {
        return Err("invalid manifest fields".into());
    }
    if proof_fields
        .iter()
        .any(|(key, value)| fields[key] != *value)
    {
        return Err("manifest does not match the fixed contract or fixture bytes".into());
    }
    verify_provenance(&fields["tools"])?;
    Ok(proof)
}

fn read_manifest(folder: &Path) -> Result<Value> {
    let path = folder.join(MANIFEST_NAME);
    bounded_file(&path, MAX_MANIFEST_BYTES)?;
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(format!("{MANIFEST_NAME} must be 1..{MAX_MANIFEST_BYTES} bytes").into());
    }
    Ok(serde_json::from_slice(&bytes)?)
}

fn verify_provenance(tools: &Value) -> Result<()> {
    if tools.as_object().is_none_or(|fields| {
        fields.len() != 3
            || ["ffmpeg", "ffprobe", "pattern_sha256"]
                .iter()
                .any(|key| !fields.contains_key(*key))
    }) {
        return Err("invalid generator provenance".into());
    }
    for tool in [&tools["ffmpeg"], &tools["ffprobe"]] {
        if tool.as_object().is_none_or(|fields| fields.len() != 2)
            || tool["version"].as_str().is_none_or(str::is_empty)
            || !valid_digest(&tool["sha256"])
        {
            return Err("invalid FFmpeg tool provenance".into());
        }
    }
    if !valid_digest(&tools["pattern_sha256"]) {
        return Err("invalid pattern executable fingerprint".into());
    }
    Ok(())
}

pub(crate) fn check_pair(checker: &Path, index: &Path, stream: &Path) -> Result<()> {
    let mut command = Command::new(checker);
    command.stdin(Stdio::null()).arg(index).arg(stream);
    run_tool(command, false)?;
    Ok(())
}
