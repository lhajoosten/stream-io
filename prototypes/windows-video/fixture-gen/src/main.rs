mod contract;
mod process;

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, symlink_metadata};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

use serde_json::{Value, json};

use contract::{
    FRAME_COUNT, MANIFEST_NAME, MAX_STREAM_BYTES, Profile, check_pair, describe_pair,
    inspect_stream, sha256, verify_manifest,
};
use process::{RunningChild, run_tool, tool_path};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "usage: stream-io-fixture {generate,verify} BUNDLE --fixture-check PATH [--pattern-emitter PATH] [--ffmpeg PATH] [--ffprobe PATH] [--profile {1080p60,1440p60}]";

fn encode(stream: &Path, emitter: &Path, ffmpeg: &Path, profile: Profile) -> Result<()> {
    // The source is always 1080p. Only the optional profile resizes it.
    let geometry = if profile == Profile::Qhd {
        "2560:1440:"
    } else {
        ""
    };
    let level = profile.level();
    let level = format!("{}.{}", level / 10, level % 10);
    let scale =
        format!("scale={geometry}in_range=pc:out_range=tv:out_color_matrix=bt709,format=yuv420p");
    let mut pattern = RunningChild::spawn(Command::new(emitter).stdout(Stdio::piped()))?;
    let input = pattern.take_stdout().expect("emitter stdout is piped");
    let mut command = Command::new(ffmpeg);
    command
        .stdin(input)
        .args([
            "-nostdin", "-v", "error", "-xerror", "-n", "-f", "rawvideo", "-pixel_format", "bgr0",
            "-video_size", "1920x1080", "-framerate", "60", "-i", "pipe:0",
            "-vf", &scale, "-filter_threads", "1", "-threads", "1", "-frames:v", "60", "-an",
            "-c:v", "libx264", "-preset", "veryfast", "-tune", "zerolatency", "-profile:v", "main",
            "-level:v", &level, "-crf", "18", "-g", "60", "-bf", "0", "-x264-params",
            "cabac=1:scenecut=0:repeat-headers=1:aud=1:colorprim=bt709:transfer=bt709:colormatrix=bt709",
            "-colorspace", "bt709", "-color_range", "tv", "-color_trc", "bt709",
            "-color_primaries", "bt709", "-fs", &MAX_STREAM_BYTES.to_string(), "-f", "h264",
        ])
        .arg(stream);
    run_tool(command, false)?;
    if !pattern.wait(Duration::from_secs(10))?.success() {
        return Err("synthetic pattern emitter failed".into());
    }
    Ok(())
}

fn tool_provenance(tool: &Path) -> Result<Value> {
    let mut command = Command::new(tool);
    command.stdin(Stdio::null()).arg("-version");
    let bytes = run_tool(command, false)?;
    let text = std::str::from_utf8(&bytes)?;
    let version = text
        .lines()
        .next()
        .filter(|line| !line.is_empty())
        .ok_or("missing tool version")?;
    Ok(json!({"version": version, "sha256": sha256(tool)?}))
}

fn write_manifest(path: &Path, manifest: &Value) -> Result<()> {
    let text = serde_json::to_string_pretty(manifest)?;
    // Match the hashed fixture recipe's sorted, ASCII JSON, including tool provenance.
    let mut file = File::create(path)?;
    for segment in text.split_inclusive(|character: char| character >= '\u{7f}') {
        if let Some((position, character)) = segment.char_indices().next_back()
            && character >= '\u{7f}'
        {
            file.write_all(&segment.as_bytes()[..position])?;
            for unit in character.encode_utf16(&mut [0; 2]) {
                write!(file, "\\u{unit:04x}")?;
            }
        } else {
            file.write_all(segment.as_bytes())?;
        }
    }
    file.write_all(b"\n")?;
    Ok(())
}

fn new_destination(folder: &Path) -> Result<()> {
    match symlink_metadata(folder) {
        Ok(_) => Err("output bundle path must not already exist".into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn publish(staging: &Path, destination: &Path, names: [&str; 3]) -> Result<()> {
    fs::create_dir(destination)?;
    let mut created = Vec::new();
    let result: io::Result<()> = (|| {
        for name in names {
            let path = destination.join(name);
            let mut source = File::open(staging.join(name))?;
            let mut target = File::create_new(&path)?;
            created.push(path);
            io::copy(&mut source, &mut target)?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        for path in created.into_iter().rev() {
            let _ = fs::remove_file(path);
        }
        let _ = fs::remove_dir(destination);
        return Err(error.into());
    }
    Ok(())
}

struct Tools {
    checker: PathBuf,
    ffprobe: PathBuf,
    ffmpeg: PathBuf,
}

fn generate(folder: &Path, tools: &Tools, emitter: &Path, profile: Profile) -> Result<String> {
    new_destination(folder)?;
    let staging = tempfile::Builder::new()
        .prefix(".stream-io-fixture-")
        .tempdir_in(folder.parent().ok_or("missing bundle parent")?)?;
    let stream = staging.path().join(profile.stream_name());
    let index = staging.path().join(profile.index_name());
    encode(&stream, emitter, &tools.ffmpeg, profile)?;
    fs::write(
        &index,
        inspect_stream(&stream, &tools.ffprobe, &tools.ffmpeg, profile, run_tool)?,
    )?;
    check_pair(&tools.checker, &index, &stream)?;
    let mut manifest = describe_pair(staging.path(), profile)?;
    manifest["tools"] = json!({
        "ffmpeg": tool_provenance(&tools.ffmpeg)?,
        "ffprobe": tool_provenance(&tools.ffprobe)?,
        "pattern_sha256": sha256(emitter)?,
    });
    write_manifest(&staging.path().join(MANIFEST_NAME), &manifest)?;
    // The manifest is the completion marker, published after the stream and CSV.
    publish(
        staging.path(),
        folder,
        [&profile.stream_name(), &profile.index_name(), MANIFEST_NAME],
    )?;
    Ok(stream_digest(&manifest))
}

fn stream_digest(proof: &Value) -> String {
    proof["stream"]["sha256"]
        .as_str()
        .expect("generated digest")
        .to_string()
}

fn verify(folder: &Path, tools: &Tools, profile: Profile) -> Result<String> {
    let proof = verify_manifest(folder, profile)?;
    let index = folder.join(profile.index_name());
    let stream = folder.join(profile.stream_name());
    if inspect_stream(&stream, &tools.ffprobe, &tools.ffmpeg, profile, run_tool)?.as_bytes()
        != fs::read(&index)?
    {
        return Err("v1 index differs from independently derived access unit metadata".into());
    }
    check_pair(&tools.checker, &index, &stream)?;
    Ok(stream_digest(&proof))
}

struct Options {
    bundle: PathBuf,
    checker: PathBuf,
    emitter: Option<PathBuf>,
    ffmpeg: OsString,
    ffprobe: OsString,
    profile: Profile,
}

fn parse_profile(value: &OsStr) -> Result<Profile> {
    match value.to_str() {
        Some("1080p60") => Ok(Profile::Baseline),
        Some("1440p60") => Ok(Profile::Qhd),
        _ => Err("expected profile 1080p60 or 1440p60".into()),
    }
}

struct ParsedOptions {
    checker: Option<PathBuf>,
    emitter: Option<PathBuf>,
    ffmpeg: OsString,
    ffprobe: OsString,
    profile: Profile,
}

fn parse_option_values(mut args: impl Iterator<Item = OsString>) -> Result<ParsedOptions> {
    let mut checker = None;
    let mut emitter = None;
    let mut ffmpeg = OsString::from("ffmpeg");
    let mut ffprobe = OsString::from("ffprobe");
    let mut profile = Profile::Baseline;
    while let Some(option) = args.next() {
        let (name, inline) = option
            .to_str()
            .and_then(|option| option.split_once('='))
            .map_or((option.as_os_str(), None), |(name, value)| {
                (OsStr::new(name), Some(value.into()))
            });
        let value = inline
            .or_else(|| args.next())
            .ok_or_else(|| format!("missing value for {}", name.to_string_lossy()))?;
        match name.to_str() {
            Some("--fixture-check") => checker = Some(value.into()),
            Some("--pattern-emitter") => emitter = Some(value.into()),
            Some("--ffmpeg") => ffmpeg = value,
            Some("--ffprobe") => ffprobe = value,
            Some("--profile") => {
                profile = parse_profile(&value)?;
            }
            _ => return Err(format!("unknown option {}", name.to_string_lossy()).into()),
        }
    }
    Ok(ParsedOptions {
        checker,
        emitter,
        ffmpeg,
        ffprobe,
        profile,
    })
}

fn options(mut args: impl Iterator<Item = OsString>) -> Result<Options> {
    let mode = args.next().ok_or("provide generate or verify")?;
    let generate = match mode.to_str() {
        Some("generate") => true,
        Some("verify") => false,
        _ => return Err("expected generate or verify".into()),
    };
    let bundle = args
        .next()
        .filter(|path| !path.is_empty())
        .ok_or("missing bundle path")?;
    let ParsedOptions {
        checker,
        emitter,
        ffmpeg,
        ffprobe,
        profile,
    } = parse_option_values(args)?;
    if generate && emitter.is_none() {
        return Err("generate requires --pattern-emitter".into());
    }
    Ok(Options {
        bundle: bundle.into(),
        checker: checker.ok_or("--fixture-check is required")?,
        emitter: if generate { emitter } else { None },
        ffmpeg,
        ffprobe,
        profile,
    })
}

fn execute(options: Options) -> Result<String> {
    // Resolve only the parent, so generate can reject a dangling or valid destination symlink.
    let folder = options
        .bundle
        .parent()
        .filter(|root| !root.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()?
        .join(
            options
                .bundle
                .file_name()
                .unwrap_or(options.bundle.as_os_str()),
        );
    let tools = Tools {
        checker: options.checker.canonicalize()?,
        ffmpeg: tool_path(&options.ffmpeg)?,
        ffprobe: tool_path(&options.ffprobe)?,
    };
    match options.emitter {
        Some(emitter) => generate(&folder, &tools, &emitter.canonicalize()?, options.profile),
        None => verify(&folder, &tools, options.profile),
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let options = match options(args.into_iter()) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("{USAGE}\nerror: {error}");
            return ExitCode::from(2);
        }
    };
    match execute(options) {
        Ok(digest) => {
            println!("ok synthetic_aus={FRAME_COUNT} sha256={digest}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
