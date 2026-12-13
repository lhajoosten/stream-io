use super::*;

struct Fixture {
    folder: tempfile::TempDir,
    environment: Environment,
}

impl Fixture {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let tools = folder.path().join("VC tools");
        let binary = tools.join("bin/Hostx64/x64");
        fs::create_dir_all(&binary).unwrap();
        for name in ["cl.exe", "dumpbin.exe"] {
            fs::write(binary.join(name), []).unwrap();
        }
        let environment = [
            ("VSCMD_ARG_HOST_ARCH", "X64".into()),
            ("VSCMD_ARG_TGT_ARCH", "x64".into()),
            ("VCToolsVersion", "14.44.35207".into()),
            ("WindowsSDKVersion", "10.0.26100.0\\".into()),
            ("VCToolsInstallDir", tools.into_os_string()),
            ("_cl_", "stale flags".into()),
            ("CL", "stale flags".into()),
            ("LINK", "stale flags".into()),
            ("_LINK_", "stale flags".into()),
        ]
        .map(|(key, value)| (key.into(), value))
        .into();
        for file in DECODER_INPUTS {
            let input = folder.path().join(file);
            fs::create_dir_all(input.parent().unwrap()).unwrap();
            fs::write(input, []).unwrap();
        }
        Self {
            folder,
            environment,
        }
    }

    fn decoder(&self, out: &Path, profile: &str) -> io::Result<NativeBuild> {
        NativeBuild::decoder(
            self.folder.path(),
            out,
            Some(OsStr::new(profile)),
            &self.environment,
        )
    }
}

#[test]
fn profiles_pass_only_fixed_flags_and_inspect_each_binary() {
    let mut fixture = Fixture::new();
    for (profile, define, executable, synthetic) in [
        ("", None, "video-decode.exe", false),
        (
            "decode-1440",
            Some("/DSTREAM_IO_DESKTOP_1440=1"),
            "video-decode-1440.exe",
            false,
        ),
        (
            "decode-1440-120",
            Some("/DSTREAM_IO_DESKTOP_120=1440"),
            "video-decode-1440-120.exe",
            false,
        ),
        (
            "decode-1600-120",
            Some("/DSTREAM_IO_DESKTOP_120=1600"),
            "video-decode-1600-120.exe",
            false,
        ),
        (
            "decode-1800-120",
            Some("/DSTREAM_IO_DESKTOP_120=1800"),
            "video-decode-1800-120.exe",
            false,
        ),
        (
            "",
            Some("/DSTREAM_IO_SYNTHETIC_KIT"),
            "video-decode.exe",
            true,
        ),
    ] {
        if synthetic {
            fixture
                .environment
                .insert("stream_io_synthetic_kit".into(), "1".into());
        }
        let output = fixture
            .folder
            .path()
            .join(if synthetic { "private kit" } else { profile })
            .join("new output");
        let build = fixture.decoder(&output, profile).unwrap();
        let mut calls = Vec::new();
        let ok = build
            .run(&mut |command, phase| -> io::Result<_> {
                calls.push(phase);
                let name = Path::new(command.get_program()).file_name().unwrap();
                let args: Vec<_> = command.get_args().map(OsStr::to_os_string).collect();
                assert_eq!(command.get_current_dir(), Some(output.as_path()));
                assert!(!command.get_envs().any(|(key, _)| {
                    ["CL", "_CL_", "LINK", "_LINK_"]
                        .iter()
                        .any(|name| key.eq_ignore_ascii_case(OsStr::new(name)))
                }));
                if phase == Phase::Compile {
                    assert_eq!(name, "cl.exe");
                    assert!(command.get_program().to_string_lossy().contains("VC tools"));
                    let mut expected: Vec<OsString> = [
                        "/nologo",
                        "/Bv",
                        "/std:c++17",
                        "/utf-8",
                        "/EHsc",
                        "/O2",
                        "/MT",
                        "/W4",
                        "/WX",
                        "/DUNICODE",
                        "/D_UNICODE",
                        "/D_WIN32_WINNT=0x0A00",
                    ]
                    .map(Into::into)
                    .into();
                    expected.extend(define.map(OsString::from));
                    expected.push(format!("/Fe{executable}").into());
                    expected.extend(
                        DECODER_INPUTS
                            .iter()
                            .map(|name| fixture.folder.path().join(name).into_os_string()),
                    );
                    expected.extend(
                        ["/link", "/MACHINE:X64"]
                            .into_iter()
                            .chain(DECODER_LIBS.iter().copied())
                            .map(OsString::from),
                    );
                    assert_eq!(args, expected);
                    Ok((0, Vec::new()))
                } else {
                    assert_eq!(name, "dumpbin.exe");
                    assert_eq!(args, ["/headers", executable]);
                    Ok((0, b"PE x64 receipt\n".to_vec()))
                }
            })
            .unwrap();
        assert_eq!(ok, 0);
        assert!(matches!(calls.as_slice(), [Phase::Compile, Phase::Inspect]));
        assert_eq!(
            fs::read(output.join("headers.txt")).unwrap(),
            b"PE x64 receipt\n"
        );
    }
}

#[test]
fn rejects_bad_toolchains_profiles_and_existing_outputs() {
    let mut fixture = Fixture::new();
    let output = fixture.folder.path().join("output");
    for invalid in [
        "/DSTREAM_IO_SYNTHETIC_KIT",
        "decode-1080",
        "decode-1440-60",
        "DECODE-1440",
    ] {
        assert!(fixture.decoder(&output, invalid).is_err());
    }
    fixture.environment.insert(KIT.into(), "yes & cl".into());
    assert!(fixture.decoder(&output, "").is_err());
    fixture.environment.insert(KIT.into(), "1".into());
    assert!(fixture.decoder(&output, "decode-1440").is_err());
    fixture.environment.remove(OsStr::new(KIT));
    for (name, value) in [
        ("VSCMD_ARG_HOST_ARCH", "x86"),
        ("VSCMD_ARG_TGT_ARCH", "arm64"),
        ("VCToolsVersion", "14.43.0"),
        ("WindowsSDKVersion", "10.0.26000.0\\"),
        ("VCToolsInstallDir", "relative"),
    ] {
        let previous = fixture
            .environment
            .insert(name.into(), value.into())
            .unwrap();
        assert!(fixture.decoder(&output, "").is_err());
        fixture.environment.insert(name.into(), previous);
    }
    assert!(!output.exists());
    fs::create_dir(&output).unwrap();
    fs::write(output.join("owner"), b"keep").unwrap();
    assert_eq!(
        fixture.decoder(&output, "").err().unwrap().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(output.join("owner")).unwrap(), b"keep");
}

#[test]
fn compile_failure_skips_inspection_and_does_not_replace_receipts() {
    let fixture = Fixture::new();
    let output = fixture.folder.path().join("failed");
    let build = fixture.decoder(&output, "").unwrap();
    let code = build
        .run(&mut |_: &mut Command, phase| -> io::Result<_> {
            assert!(phase == Phase::Compile);
            Ok((42, Vec::new()))
        })
        .unwrap();
    assert_eq!(code, 42);
    assert!(!output.join("headers.txt").exists());

    let output = fixture.folder.path().join("collision");
    let build = fixture.decoder(&output, "").unwrap();
    let headers = output.join("headers.txt");
    let result = build.run(&mut |_: &mut Command, phase| -> io::Result<_> {
        assert!(phase == Phase::Compile);
        fs::write(&headers, b"keep")?;
        Ok((0, Vec::new()))
    });
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(headers).unwrap(), b"keep");
}
