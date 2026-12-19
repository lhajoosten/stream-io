//! Two isolated processes exercise the public API on the disposable
//! enrolled pair. No device callbacks, UI automation or real codecs.
use super::*;
use std::cell::RefCell;
use stream_io_native_session::live::{
    BitrateSelection, Display, EncoderObservation, Endpoint, Failure, Limit, Share, ShareLength,
    Stage, WindowSelection,
    gameplay::{Action, Handle, PadEvent, Phase, Reason, Session, Status},
};

fn request(dir: &Path, role: Role, adapter: &str) -> Share {
    let host = role == Role::Host;
    let binary = codecs().join(if host {
        "video-share.exe"
    } else {
        "video-decode.exe"
    });
    if host && !binary.exists() {
        fs::copy(codecs().join("video-encode.exe"), &binary).unwrap();
    }
    let digest = ring::digest::digest(&ring::digest::SHA256, &fs::read(&binary).unwrap());
    Share {
        endpoint: if host {
            Endpoint::Host(
                Display::parse(adapter, "2", "0x2704", "00000000:0000ABCD", "DISPLAY3").unwrap(),
            )
        } else {
            Endpoint::Laptop(adapter.parse().unwrap())
        },
        executable: binary,
        expected_sha256: digest.as_ref().try_into().unwrap(),
        fixture: dir.to_owned(),
    }
}

#[derive(Default)]
struct Owner {
    approved: bool,
    active: bool,
    observed: bool,
    released: bool,
    lost_audio: bool,
    revoked_input: bool,
    interrupted: bool,
}

struct OwnerContext<'a> {
    case: &'a str,
    role: Role,
    dir: &'a Path,
    handle: &'a Handle,
}

impl OwnerContext<'_> {
    fn host(&self) -> bool {
        self.role == Role::Host
    }
}

impl Owner {
    fn poll(&mut self, context: &OwnerContext<'_>) {
        let OwnerContext { case, handle, .. } = *context;
        let host = context.host();
        let status = handle.poll();
        if case == "pending" && host && codecs().join("encoded").exists() {
            handle.stop();
            return;
        }
        if status.phase != Phase::Live || self.activate(&status, context) {
            return;
        }
        self.observe(&status, context);
        self.interrupt(&status, context);
        self.release(&status, context);
    }

    fn activate(&mut self, status: &Status, context: &OwnerContext<'_>) -> bool {
        let handle = context.handle;
        let host = context.host();
        if !self.approved {
            assert!(!status.audio && !status.input && !status.local_input && !status.local_audio);
            assert!(!handle.pad_event(PadEvent::Focus));
            if host && status.tick < 2 {
                return true;
            }
            self.approved = handle.set_audio(true) && handle.set_input(true);
            return true;
        }
        if !self.active && status.input && status.audio {
            self.active = Self::activate_channels(status, context);
            return true;
        }
        false
    }

    fn activate_channels(status: &Status, context: &OwnerContext<'_>) -> bool {
        let handle = context.handle;
        let host = context.host();
        if host {
            handle.push_timed_audio_at(status.audio_epoch, [7; 480], 1_000)
                && handle.push_timed_audio_at(status.audio_epoch, [-3; 480], 11_000)
        } else {
            handle.pad_event(PadEvent::Focus)
                && handle.pad_event(PadEvent::Pointer(1919, 1079))
                && handle.pad_event(PadEvent::Input(Action::Right))
                && handle.pad_event(PadEvent::Input(Action::A(true)))
        }
    }

    fn observe(&mut self, status: &Status, context: &OwnerContext<'_>) {
        let handle = context.handle;
        let host = context.host();
        if host && status.a && status.pointer == Some((1919, 1079)) && status.position == 1 {
            self.observed = true;
        }
        if !host
            && !self.observed
            && let Some(first) = handle.pull_audio_at(status.audio_epoch)
        {
            let next = handle.pull_audio_at(status.audio_epoch).unwrap();
            assert_eq!((first.pts, next.pts), (0, 480));
            assert_eq!(
                (first.captured_us, next.captured_us),
                (Some(1_000), Some(11_000))
            );
            assert_eq!(first.pcm, [7; 480]);
            assert_eq!(next.pcm, [-3; 480]);
            assert_eq!(first.tick, next.tick);
            assert_eq!(first.source_us, 1_000 + u64::from(first.tick));
            self.observed = true;
        }
    }

    fn interrupt(&mut self, status: &Status, context: &OwnerContext<'_>) {
        let OwnerContext {
            case,
            role,
            dir,
            handle,
        } = *context;
        let host = context.host();
        if self.observed && !self.interrupted && status.tick >= 7 {
            match (case, host) {
                ("host-stop", true) | ("laptop-stop", false) => handle.stop(),
                ("revoke", true) => {
                    assert_eq!(review(dir, role, |_| true).unwrap(), Change::Revoked)
                }
                ("trial" | "long", false) => {
                    // Local device failure while still holding A.
                    assert!(handle.set_audio(false));
                }
                _ => (),
            }
            self.interrupted = true;
        }
    }

    fn release(&mut self, status: &Status, context: &OwnerContext<'_>) {
        let handle = context.handle;
        let host = context.host();
        if status.audio_revoked && status.input && status.a {
            self.lost_audio = true;
        }
        if status.tick >= 15 && !host && self.lost_audio && !self.released {
            self.released = handle.pad_event(PadEvent::Blur);
        }
        self.release_host(status, context);
        self.revoked_input |= status.input_revoked;
    }
    fn release_host(&mut self, status: &Status, context: &OwnerContext<'_>) {
        let handle = context.handle;
        let host = context.host();
        if host && self.observed && !status.a && !status.pad_focused && status.pointer.is_none() {
            self.released = true;
        }
        if host && status.tick >= 24 && self.released && status.input {
            assert!(handle.set_input(false));
        }
    }
}

fn bitrate_case(case: &str, host: bool) -> (&str, Option<u32>) {
    if let Some(base) = case.strip_prefix("b120-") {
        (base, Some(120))
    } else if let Some(base) = case.strip_prefix("b240-") {
        (base, Some(240))
    } else {
        let rate = match case {
            "window-mismatch-default" if host => Some(120),
            "window-mismatch-bitrate" => Some(if host { 120 } else { 240 }),
            "window-wrong-bitrate" => Some(240),
            _ => None,
        };
        (case, rate)
    }
}

fn target_120(case: &str, host: bool) -> Option<u32> {
    match case {
        "window-120-1440-trial" | "window-120-1440-long" => Some(1440),
        "window-120-1600-trial" | "window-120-1600-long" => Some(1600),
        "window-120-1800-trial"
        | "window-120-1800-long"
        | "window-120-stop"
        | "window-120-revoke"
        | "window-mismatch-bitrate"
        | "window-wrong-bitrate"
        | "window-mismatch-120-length" => Some(1800),
        "window-mismatch-120-size" => Some(if host { 1600 } else { 1800 }),
        "window-mismatch-120-rate" if host => Some(1440),
        _ => None,
    }
}

fn high_resolution(case: &str, host: bool) -> bool {
    match case {
        "window-1440-trial"
        | "window-1440-long"
        | "window-mismatch-length"
        | "window-1440-exit"
        | "window-1440-stall"
        | "window-1440-truncated" => true,
        "window-mismatch-host" => host,
        "window-mismatch-laptop" | "window-mismatch-120-rate" => !host,
        _ => false,
    }
}

fn long_session(case: &str, host: bool) -> bool {
    match case {
        "long" | "window-long" | "window-1440-long" | "window-mismatch-laptop" => true,
        "wrong-length" | "window-mismatch-length" | "window-mismatch-120-length" => host,
        "window-120-1440-long" | "window-120-1600-long" | "window-120-1800-long" => true,
        _ => false,
    }
}

fn high_codec(request: Share) -> Share {
    named_codec(request, "1440")
}

fn named_codec(mut request: Share, suffix: &str) -> Share {
    // Identical bytes under both names exercise the independent name check.
    let binary = codecs().join(match request.endpoint.role() {
        Role::Host => format!("video-share-{suffix}.exe"),
        Role::Laptop => format!("video-decode-{suffix}.exe"),
    });
    if !binary.exists() {
        fs::copy(&request.executable, &binary).unwrap();
    }
    request.executable = binary;
    request
}

// Use the same isolated pair and codecs to cover the app's public API
// without constructing a gameplay session or granting optional channels.
#[derive(Clone, Copy)]
struct WindowCase<'a> {
    case: &'a str,
    host: bool,
    length: ShareLength,
}

fn run_window_case(
    request: Share,
    scenario: WindowCase<'_>,
    selection: WindowSelection,
    stop: &dyn Fn() -> bool,
    trace: &mut stream_io_native_session::live::DesktopTrace,
) -> std::result::Result<stream_io_native_session::live::Report, Failure> {
    let WindowCase { host, length, .. } = scenario;
    let WindowSelection { height, fps, mbps } = selection;
    match mbps {
        _ if height == 1440 && fps == 60 => request
            .run_window_traced(length, WindowSelection { height, fps, mbps }, stop, trace)
            .map(|(report, _)| report),
        _ if fps == 120 && height == 1440 => request
            .run_window_traced(length, WindowSelection { height, fps, mbps }, stop, trace)
            .map(|(report, transport)| {
                verify_transport(host, &report, &transport);
                report
            }),
        _ => run_untraced_window(request, length, selection, stop),
    }
}

fn run_untraced_window(
    request: Share,
    length: ShareLength,
    selection: WindowSelection,
    stop: &dyn Fn() -> bool,
) -> std::result::Result<stream_io_native_session::live::Report, Failure> {
    let WindowSelection { height, fps, mbps } = selection;
    match mbps {
        Some(rate) => request.run_window_bitrate(
            length,
            BitrateSelection {
                height,
                fps,
                mbps: rate,
            },
            stop,
        ),
        None if fps == 120 => request.run_window_120(length, height, stop),
        None if height == 1440 => request.run_window_1440(length, stop),
        None => request.run_window(length, stop),
    }
}

fn verify_transport(
    host: bool,
    report: &stream_io_native_session::live::Report,
    transport: &stream_io_native_session::live::TransportMeasurements,
) {
    if host {
        assert!(
            transport
                .writes()
                .map(|(tick, _)| tick)
                .eq(report.frames.iter().map(|frame| frame.tick))
        );
        // The first ACK may arrive before the second send. Only
        // tick zero can have blocked the two-picture window.
        let waits: Vec<_> = transport.ack_waits().collect();
        assert!(matches!(waits.as_slice(), [] | [(0, _)]));
    } else {
        assert_eq!(transport.writes().count(), 0);
        assert_eq!(transport.ack_waits().count(), 0);
    }
}

fn window(request: Share, case: &str, host: bool, length: ShareLength, mbps: Option<u32>) {
    let cancel_here = matches!(
        (case, host),
        ("window-pending", true) | ("window-stop" | "window-120-stop", false)
    );
    let marker = codecs().join(if case == "window-pending" {
        "encoded"
    } else {
        "active"
    });
    let revoke = case == "window-120-revoke" && host;
    let revoked = std::cell::Cell::new(false);
    let dir = request.fixture.clone();
    let mismatched = case.starts_with("window-mismatch-");
    let stop_after_peer = mismatched && host;
    let peer_finished = dir.join("mismatched-laptop-finished");
    let stop = || {
        if revoke && !revoked.get() && marker.exists() {
            assert_eq!(review(&dir, Role::Host, |_| true).unwrap(), Change::Revoked);
            revoked.set(true);
        }
        (cancel_here && marker.exists()) || (stop_after_peer && peer_finished.exists())
    };
    let output = target_120(case, host);
    let (request, height, fps) = if let Some(height) = output {
        (named_codec(request, &format!("{height}-120")), height, 120)
    } else if high_resolution(case, host) {
        (high_codec(request), 1440, 60)
    } else {
        (request, 1080, 60)
    };
    let mut trace = stream_io_native_session::live::DesktopTrace::collecting();
    let selection = WindowSelection { height, fps, mbps };
    let result = run_window_case(
        request,
        WindowCase { case, host, length },
        selection,
        &stop,
        &mut trace,
    );
    assert_eq!(revoked.get(), revoke);
    verify_window_trace(height, host, &result, &trace);
    verify_window_result(WindowCase { case, host, length }, result, &trace);
}

fn verify_window_trace(
    height: u32,
    host: bool,
    result: &std::result::Result<stream_io_native_session::live::Report, Failure>,
    trace: &stream_io_native_session::live::DesktopTrace,
) {
    if height == 1440 && result.is_ok() {
        assert_eq!(trace.incident(), None);
    }
    if height == 1440
        && let Ok(report) = &result
    {
        if host {
            assert!(trace.maxima().any(|e| e == (1, 0, 345, 0)));
        } else {
            assert_eq!(trace.summary().0, 1);
            assert_eq!(trace.summary().1, 456);
        }
        let stages: &[u8] = if host { &[11, 12, 17] } else { &[13, 14, 15] };
        for &stage in stages {
            let ticks = trace.events().filter(|e| e.0 == stage).map(|e| e.1);
            if stage == 17 {
                assert_eq!(ticks.count(), report.frames.len());
            } else {
                assert!(ticks.eq(report.frames.iter().map(|frame| frame.tick)));
            }
        }
    }
}

fn verify_window_result(
    scenario: WindowCase<'_>,
    result: std::result::Result<stream_io_native_session::live::Report, Failure>,
    trace: &stream_io_native_session::live::DesktopTrace,
) {
    use stream_io_native_session::live::{Presenter, Preset};
    let WindowCase { case, host, length } = scenario;
    let mismatched = case.starts_with("window-mismatch-");
    let stop_after_peer = mismatched && host;
    let output = target_120(case, host);
    let cancel_here = matches!(
        (case, host),
        ("window-pending", true) | ("window-stop" | "window-120-stop", false)
    );
    if stop_after_peer {
        assert_eq!(result.unwrap_err(), Failure::Cancelled);
    } else if mismatched {
        assert_eq!(result.unwrap_err(), Failure::At(Stage::Connection));
    } else if host
        && matches!(
            case,
            "window-1440-exit" | "window-1440-stall" | "window-1440-truncated"
        )
    {
        verify_encoder_failure(case, result.unwrap_err(), trace);
    } else if case == "window-wrong-bitrate" {
        assert_ne!(result.unwrap_err(), Failure::Cleanup);
    } else if output.is_some() && !matches!(case, "window-120-stop" | "window-120-revoke") {
        let report = result.unwrap();
        assert_eq!(report.presenter, Presenter::Reference);
        assert!(!report.saved && report.gpu_misses.is_none());
        assert_eq!(report.frames.len(), 2);
        assert_eq!(report.frames[0].tick, 0);
        assert_eq!(report.frames[1].tick, length.ticks_120() - 1);
        assert_eq!(report.timing.probes.len(), 5);
        assert!(report.timing.ordered(true));
    } else if matches!(
        case,
        "window-trial" | "window-long" | "window-1440-trial" | "window-1440-long"
    ) {
        let report = result.unwrap();
        assert_eq!(report.preset, Preset::Balanced);
        assert_eq!(report.presenter, Presenter::Reference);
        assert!(!report.saved);
        assert_eq!(report.frames.len(), 2);
        let last = if length == ShareLength::UpTo65Minutes {
            233_999
        } else {
            4
        };
        assert_eq!(report.frames[1].tick, last);
    } else if cancel_here {
        assert_eq!(result.unwrap_err(), Failure::Cancelled);
    } else {
        assert_ne!(result.unwrap_err(), Failure::Cleanup);
    }
}

fn verify_encoder_failure(
    case: &str,
    failure: Failure,
    trace: &stream_io_native_session::live::DesktopTrace,
) {
    use stream_io_native_session::live::{Cause, EncoderCategory, EncoderStage, Operation};
    let incident = trace.incident().expect("missing failure evidence");
    if case == "window-1440-truncated" {
        assert_eq!(incident.operation, Operation::EncoderRead);
        assert_eq!(incident.cause, Cause::UnexpectedEof);
        assert_eq!(incident.last_ack, Some(0));
    } else if case == "window-1440-stall" {
        assert_eq!(incident.operation, Operation::EncoderRead);
        assert_eq!(incident.cause, Cause::IdleDeadline);
    } else {
        assert_eq!(incident.helper_exit, Some(1));
        assert_eq!(incident.encoder_category, Some(EncoderCategory::Error));
        assert_eq!(incident.encoder_stage, Some(EncoderStage::ProcessDxgiInput));
    }
    let observation = match case {
        "window-1440-exit" => EncoderObservation::ExitError,
        "window-1440-stall" => EncoderObservation::Deadline(Limit::Inactivity),
        _ => EncoderObservation::Interrupted,
    };
    if case == "window-1440-exit" {
        assert_eq!(trace.total(), 0);
    } else {
        // Both the stalled process and truncated stream fail after a
        // successful first picture. Its completed ACK must survive.
        assert!(trace.events().any(|e| e.0 == 12 && e.1 == 0));
        assert!(trace.events().any(|e| e == (1, 0, 345, 0)));
    }
    assert_eq!(
        failure,
        Failure::DesktopEncode {
            streaming: case != "window-1440-exit",
            observation,
        }
    );
}

fn failed_encoder_adapter(case: &str) -> Option<&'static str> {
    match case {
        "window-1440-exit" => Some("15"), // failed exit before first frame
        "window-1440-stall" => Some("3"), // blocks after first frame
        "window-1440-truncated" => Some("9"), // successful exit without END
        _ => None,
    }
}

fn adapter_for_case(case: &str, host: bool) -> &'static str {
    if let Some(adapter) = failed_encoder_adapter(case) {
        return adapter;
    }
    match case {
        "pending" | "window-pending" if host => "13",
        "window-trial" | "window-1440-trial" => "0",
        "window-wrong-bitrate" => "41",
        "window-long" | "window-1440-long" => "17",
        "window-stop" | "window-120-stop" | "window-120-revoke" => "16",
        _ if target_120(case, host).is_some() => "0",
        "timeout" => "21",
        _ => "20",
    }
}

fn endpoint(case: &str, host: bool) {
    let role = if host { Role::Host } else { Role::Laptop };
    let suffix = if host { "server" } else { "client" };
    let dir = fixtures().join(format!("play-{case}-{suffix}"));
    let (case, mbps) = bitrate_case(case, host);
    let length = if long_session(case, host) {
        ShareLength::UpTo65Minutes
    } else {
        ShareLength::Trial
    };
    let adapter = adapter_for_case(case, host);
    let request = request(&dir, role, adapter);
    if case.starts_with("window-") {
        return window(request, case, host, length, mbps);
    }
    if case == "view-only" && host {
        assert!(request.run(|| false).is_err());
        return;
    }
    let (session, handle) = Session::new(role);
    let owner = RefCell::new(Owner::default());
    assert!(!handle.set_audio(true) && !handle.set_input(true));
    let result = request.run_gameplay(length, session, || {
        owner.borrow_mut().poll(&OwnerContext {
            case,
            role,
            dir: &dir,
            handle: &handle,
        });
        false
    });
    let owner = owner.into_inner();
    let status = handle.poll();
    assert_eq!(status.phase, Phase::Ended);
    assert!(!status.input && !status.audio && !status.pad_focused && !status.a && !status.b);
    assert_eq!(status.pointer, None);
    assert!(!handle.set_input(true) && !handle.set_audio(true));
    verify_gameplay_result(
        result,
        &owner,
        &status,
        &OwnerContext {
            case,
            role,
            dir: &dir,
            handle: &handle,
        },
    );
}

fn verify_gameplay_result(
    result: std::result::Result<stream_io_native_session::live::Report, Failure>,
    owner: &Owner,
    status: &Status,
    context: &OwnerContext<'_>,
) {
    let case = context.case;
    let host = context.host();
    let handle = context.handle;
    if matches!(case, "trial" | "long") {
        let report = result.unwrap();
        assert_eq!(report.frames.len(), 48);
        assert_eq!(report.timing.probes.len(), 51);
        assert_eq!(status.tick, if case == "trial" { 47 } else { 233_999 });
        assert!(status.roundtrip_us.is_some());
        assert!(owner.active && owner.observed && owner.lost_audio && owner.released);
        assert!(owner.revoked_input);
        assert_eq!(handle.reason(), None);
        if host {
            assert_eq!((status.position, status.events), (1, 2));
        }
        return;
    }
    let failure = result.unwrap_err();
    assert_ne!(failure, Failure::Cleanup);
    if matches!(case, "wrong-length" | "view-only" | "pending") {
        assert!(!owner.approved);
    } else {
        assert!(owner.approved && owner.active && owner.observed);
    }
    let expected = match (case, host) {
        ("pending" | "host-stop", true) | ("laptop-stop", false) => {
            assert_eq!(failure, Failure::Cancelled);
            None
        }
        ("host-stop", false) => Some(Reason::HostStopped),
        ("revoke", true) => Some(Reason::Revoked),
        ("timeout", false) => Some(Reason::Timeout),
        _ => None,
    };
    assert_eq!(handle.reason(), expected, "{case} {host} {failure:?}");
}

fn launch(case: &str, host: bool, dir: &Path) -> Command {
    let mut child = Command::new(std::env::current_exe().unwrap());
    let hash = ring::digest::digest(
        &ring::digest::SHA256,
        &fs::read(dir.join("peer.der")).unwrap(),
    );
    let hint: String = hash.as_ref()[..8]
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect();
    child
        .args([
            "--exact",
            "live::share::gameplay::one_authenticated_display_and_optional_channels",
            "--ignored",
            "--nocapture",
        ])
        .env("STREAM_IO_GAMEPLAY_CASE", case)
        .env(
            "STREAM_IO_GAMEPLAY_ROLE",
            if host { "host" } else { "laptop" },
        )
        .env("STREAM_IO_FIXTURE_HINT", hint)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let (case, mbps) = bitrate_case(case, host);
    if let Some(rate) = mbps {
        child.env("STREAM_IO_FIXTURE_MBPS", rate.to_string());
    }
    if let Some(height) = target_120(case, host) {
        child.env("STREAM_IO_FIXTURE_120", height.to_string());
    }
    if high_resolution(case, host) {
        child.env("STREAM_IO_FIXTURE_1440", "1");
    }
    if long_session(case, host) {
        child.env("STREAM_IO_FIXTURE_SESSION", "1");
    }
    child
}

#[test]
#[ignore = "uses only the disposable loopback pair and generated codecs"]
fn one_authenticated_display_and_optional_channels() {
    if let Ok(case) = std::env::var("STREAM_IO_GAMEPLAY_CASE") {
        endpoint(
            &case,
            std::env::var("STREAM_IO_GAMEPLAY_ROLE").unwrap() == "host",
        );
        return;
    }
    for case in [
        "trial",
        "long",
        "window-trial",
        "window-long",
        "window-1440-trial",
        "window-1440-long",
        "window-1440-exit",
        "window-1440-stall",
        "window-1440-truncated",
        "window-120-1440-trial",
        "window-120-1440-long",
        "window-120-1600-trial",
        "window-120-1600-long",
        "window-120-1800-trial",
        "window-120-1800-long",
        "b120-window-trial",
        "b240-window-long",
        "b120-window-1440-long",
        "b240-window-1440-trial",
        "b120-window-120-1440-trial",
        "b240-window-120-1440-long",
        "b120-window-120-1600-long",
        "b240-window-120-1600-trial",
        "b120-window-120-1800-trial",
        "b240-window-120-1800-long",
        "window-mismatch-default",
        "window-mismatch-bitrate",
        "window-wrong-bitrate",
        "window-120-stop",
        "window-120-revoke",
        "window-mismatch-120-length",
        "window-mismatch-120-size",
        "window-mismatch-120-rate",
        "window-mismatch-host",
        "window-mismatch-laptop",
        "window-mismatch-length",
        "window-pending",
        "window-stop",
        "wrong-length",
        "view-only",
        "pending",
        "host-stop",
        "laptop-stop",
        "revoke",
        "timeout",
    ] {
        clear();
        let (host, laptop) = pair(&format!("play-{case}"));
        let occupied = matches!(case, "window-trial" | "window-mismatch-120-size").then(|| {
            let saved = fs::read_to_string(host.join("host-address.txt")).unwrap();
            let listener = TcpListener::bind(saved).unwrap();
            listener.set_nonblocking(true).unwrap();
            listener
        });
        let mut server = listening(launch(case, true, &host));
        let client = launch(case, false, &laptop).output().unwrap();
        assert!(
            client.status.success(),
            "{case}: {}",
            String::from_utf8_lossy(&client.stderr)
        );
        if case.starts_with("window-mismatch-") {
            // An incompatible opening produces no authenticated offer.
            // Cancel the still-waiting Host after the Laptop times out.
            fs::write(host.join("mismatched-laptop-finished"), []).unwrap();
        }
        let mut errors = server.0.stderr.take().unwrap();
        let status = server.0.wait().unwrap();
        let mut reported = String::new();
        errors.read_to_string(&mut reported).unwrap();
        assert!(status.success(), "{case}: {reported}");
        if let Some(listener) = occupied {
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
        }
        if case == "window-wrong-bitrate" {
            assert!(codecs().join("encoded").exists());
            assert!(codecs().join("decoded").exists());
        }
        if matches!(case, "wrong-length" | "view-only") || case.starts_with("window-mismatch-") {
            assert!(!codecs().join("encoded").exists());
            assert!(!codecs().join("decoded").exists());
        }
        if matches!(
            case,
            "window-stop" | "window-120-stop" | "window-120-revoke"
        ) {
            fs::remove_file(codecs().join("active")).unwrap();
        }
        clean(&host, &laptop);
    }
}

#[test]
#[ignore = "uses disposable approved loopback pair only"]
fn local_cancel_and_role_confusion_do_not_admit() {
    clear();
    let (host, laptop) = pair("play-local");
    for (dir, role) in [(&host, Role::Host), (&laptop, Role::Laptop)] {
        for stop_at in [1, 2] {
            let polls = std::cell::Cell::new(0);
            let result = request(dir, role, "0").run_window(ShareLength::Trial, || {
                polls.set(polls.get() + 1);
                polls.get() >= stop_at
            });
            assert_eq!(result.unwrap_err(), Failure::Cancelled);
            assert_eq!(polls.get(), stop_at);
            assert!(!dir.join("share.active").exists());
        }
    }
    assert!(!codecs().join("encoded").exists());
    assert!(!codecs().join("decoded").exists());
    let (session, handle) = Session::new(Role::Laptop);
    let result =
        request(&host, Role::Host, "20").run_gameplay(ShareLength::Trial, session, || false);
    assert_eq!(result.unwrap_err(), Failure::At(Stage::Approval));
    assert_eq!(handle.poll().phase, Phase::Ended);
    let (session, handle) = Session::new(Role::Laptop);
    handle.stop();
    let result =
        request(&laptop, Role::Laptop, "20").run_gameplay(ShareLength::Trial, session, || false);
    assert_eq!(result.unwrap_err(), Failure::Cancelled);
    assert_eq!(
        review(&host, Role::Host, |_| true).unwrap(),
        Change::Revoked
    );
    let (session, handle) = Session::new(Role::Host);
    let result =
        request(&host, Role::Host, "20").run_gameplay(ShareLength::Trial, session, || false);
    assert_eq!(result.unwrap_err(), Failure::At(Stage::Approval));
    assert_eq!(handle.reason(), Some(Reason::Revoked));
    let denied = request(&host, Role::Host, "0").run_window(ShareLength::Trial, || false);
    assert_eq!(denied.unwrap_err(), Failure::At(Stage::Approval));
    clean(&host, &laptop);
}

#[test]
#[ignore = "uses disposable approved loopback pair only"]
fn window_rejects_cross_resolution_codec_names_and_wrong_hashes_before_connecting() {
    clear();
    let (host, laptop) = pair("window-pins");
    for (dir, role) in [(&host, Role::Host), (&laptop, Role::Laptop)] {
        let low = || request(dir, role, "0");
        let high = || high_codec(low());
        let mut bad = high();
        bad.expected_sha256[0] ^= 1;
        let trial = ShareLength::Trial;
        for (height, fps, rate) in [
            (1080, 120, 120),
            (1800, 60, 240),
            (1440, 90, 120),
            (1080, 60, 0),
            (1080, 60, 8),
            (1440, 120, 60),
            (1080, 60, 121),
            (1440, 120, u32::MAX),
        ] {
            let failure = low().run_window_bitrate(
                trial,
                BitrateSelection {
                    height,
                    fps,
                    mbps: rate,
                },
                || false,
            );
            assert_eq!(failure.unwrap_err(), Failure::At(Stage::Approval));
        }
        let fast = || named_codec(low(), "1440-120");
        let mut bad_fast = fast();
        bad_fast.expected_sha256[0] ^= 1;
        assert_eq!(
            fast().run_window_120(trial, 1080, || false).unwrap_err(),
            Failure::At(Stage::Approval)
        );
        for result in [
            bad_fast.run_window_120(trial, 1440, || false),
            high().run_window_120(trial, 1440, || false),
            fast().run_window_120(trial, 1600, || false),
            fast().run_window_1440(trial, || false),
            low().run_window_1440(trial, || false),
            high().run_window(trial, || false),
            high().run_for(trial, || false),
            bad.run_window_1440(trial, || false),
        ] {
            assert_eq!(result.unwrap_err(), Failure::At(Stage::Setup));
        }
        let stopped = high().run_window_1440(trial, || true);
        assert_eq!(stopped.unwrap_err(), Failure::Cancelled);
        assert_eq!(review(dir, role, |_| true).unwrap(), Change::Revoked);
        let denied_fast = fast().run_window_120(trial, 1440, || false);
        assert_eq!(denied_fast.unwrap_err(), Failure::At(Stage::Approval));
        let denied = high().run_window_1440(trial, || false);
        assert_eq!(denied.unwrap_err(), Failure::At(Stage::Approval));
    }
    assert!(!codecs().join("encoded").exists());
    assert!(!codecs().join("decoded").exists());
    clean(&host, &laptop);
}
