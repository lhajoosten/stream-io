use std::cell::RefCell;
use std::ffi::OsStr;

use serde_json::json;
use windows_packages::{HOST, LAPTOP};

use super::*;

struct Fixture {
    temp: tempfile::TempDir,
    crates: SourceCrates,
    toolchain: PathBuf,
    compiler: PathBuf,
    metadata: Metadata,
    calls: RefCell<Vec<String>>,
}

impl Fixture {
    fn new() -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let rust = root.join("rust/share/doc/rust");
        let compiler = root.join("Inno Setup 6/ISCC.exe");
        write(
            &compiler.with_file_name("license.txt"),
            "Inno Setup License: Jordan Russell and Martijn Laan. Permission is granted. https://jrsoftware.org",
        )?;
        write(
            &rust.join("COPYRIGHT-library.html"),
            "<html>Copyright notices for The Rust Standard Library\nThe Rust Project Developers\nOut-of-tree dependencies\n<pre>Rust &amp; contributors</pre></html>",
        )?;
        for name in [
            "Apache-2.0",
            "LLVM-exception",
            "MIT",
            "BSD-2-Clause",
            "ISC",
            "Unicode-3.0",
        ] {
            write(
                &rust.join("licenses").join(format!("{name}.txt")),
                &format!("Rust license {name}"),
            )?;
        }
        let crates = SourceCrates {
            host: HOST.into(),
            client: format!("{LAPTOP}/src-tauri"),
        };
        let mut packages = Vec::new();
        for (name, path) in [
            ("stream-io-audio-clock", AUDIO),
            ("stream-io-audio-output", "prototypes/windows-audio/output"),
            ("stream-io-input-fixture", INPUT),
            ("stream-io-native-session", &crates.host),
            ("stream-io-laptop-shell", &crates.client),
        ] {
            let manifest_path = root.join(path).join("Cargo.toml");
            write(&manifest_path, "local fixture")?;
            packages.push(Package {
                name: name.into(),
                version: "0.1.0".into(),
                license: None,
                source: None,
                manifest_path,
            });
        }
        for (name, version, license) in [
            ("ring", "0.17.14", "Apache-2.0 AND ISC"),
            ("webview2-com-sys", "0.39.1", "MIT"),
            ("selectors", "0.41.0", "MPL-2.0"),
            ("option-ext", "0.2.0", "MPL-2.0"),
        ] {
            let manifest_path = root.join("registry").join(name).join("Cargo.toml");
            write(&manifest_path, "cached fixture")?;
            packages.push(Package {
                name: name.into(),
                version: version.into(),
                license: Some(license.into()),
                source: Some("registry+https://github.com/rust-lang/crates.io-index".into()),
                manifest_path,
            });
        }
        for path in [
            "ring/LICENSE",
            "ring/src/polyfill/once_cell/LICENSE-APACHE",
            "ring/src/polyfill/once_cell/LICENSE-MIT",
            "ring/third_party/fiat/LICENSE",
            "option-ext/LICENSE",
            "option-ext/UNLICENSE",
            "webview2-com-sys/x64/WebView2LoaderStatic.lib",
        ] {
            write(&root.join("registry").join(path), path)?;
        }

        let mut locked = serde_json::Map::new();
        locked.insert(String::new(), json!({}));
        for (name, dev) in [
            ("react", false),
            ("react-dom", false),
            ("scheduler", false),
            ("qrcode.react", false),
            ("tailwindcss", true),
            ("rollup", true),
            ("esbuild", true),
            ("vite", true),
        ] {
            let key = format!("node_modules/{name}");
            let package = json!({"name": name, "license": "MIT", "version": "1.0.0", "dev": dev});
            let path = root.join(LAPTOP).join(&key);
            write(&path.join("package.json"), &package.to_string())?;
            let license = if ["rollup", "esbuild", "vite"].contains(&name) {
                "LICENSE.md"
            } else {
                "LICENSE"
            };
            write(&path.join(license), &format!("Original {name} text"))?;
            locked.insert(key, package);
        }
        write(
            &root.join(LAPTOP).join("package-lock.json"),
            &json!({"packages": locked}).to_string(),
        )?;

        let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for (directory, names) in [
            (
                SUPPLEMENTS,
                &[
                    "ring-webpki-copyrights.txt",
                    "curve25519-dalek-copyrights.txt",
                    "WebView2-LICENSE.txt",
                    "WebView2-NOTICE.txt",
                    "MSVC-STL.txt",
                    "qrcodegen-MIT.txt",
                ][..],
            ),
            (
                PORTABLE_SUPPLEMENTS,
                &["webview2-rs-MIT.txt", "MPL-2.0.txt"],
            ),
        ] {
            fs::create_dir_all(root.join(directory))?;
            for name in names {
                fs::copy(
                    source_root.join(directory).join(name),
                    root.join(directory).join(name),
                )?;
            }
        }
        let toolchain = root.join("rust");
        Ok(Self {
            temp,
            crates,
            toolchain,
            compiler,
            metadata: Metadata { packages },
            calls: RefCell::default(),
        })
    }

    fn tool(&self, command: &mut Command, output: Output) -> Result<Vec<u8>> {
        assert_eq!(output, Output::Capture);
        let args: Vec<_> = command.get_args().collect();
        if command.get_program() == OsStr::new("rustc") {
            assert_eq!(args, ["--print", "sysroot"]);
            return Ok(self.toolchain.to_string_lossy().as_bytes().to_vec());
        }
        assert_eq!(command.get_program(), OsStr::new("cargo"));
        assert_eq!(
            args[..7],
            [
                "metadata",
                "--frozen",
                "--format-version",
                "1",
                "--filter-platform",
                TARGET,
                "--no-default-features"
            ]
        );
        if args.len() > 7 {
            assert_eq!(args[7], "--features");
            assert!(
                ["live-test", "native-session,setup-window"]
                    .iter()
                    .any(|arg| args[8] == *arg)
            );
        }
        let current = command
            .get_current_dir()
            .unwrap()
            .strip_prefix(self.temp.path())?;
        self.calls
            .borrow_mut()
            .push(current.to_string_lossy().replace('\\', "/"));
        Ok(serde_json::to_vec(&self.metadata)?)
    }

    fn cargo(&self) -> Result<String> {
        super::cargo(
            self.temp.path(),
            &self.crates,
            &Environment::new(),
            &digest(b"webview2-com-sys/x64/WebView2LoaderStatic.lib"),
            &mut |command, output| self.tool(command, output),
        )
    }
}

fn write(path: &Path, text: &str) -> Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, text)?;
    Ok(())
}

#[test]
fn collects_frozen_windows_resolution_and_full_attribution() -> Result<()> {
    let mut fixture = Fixture::new()?;
    let cargo = fixture.cargo()?;
    assert_eq!(
        *fixture.calls.borrow(),
        [
            HOST,
            &fixture.crates.client,
            "prototypes/windows-audio/output",
            INPUT
        ]
    );
    assert_eq!(cargo.matches("--- LICENSE ---\nring/LICENSE").count(), 1);
    for marker in [
        "UNLICENSE",
        "WebView2 SDK 1.0.3800.47",
        "Microsoft C++ Standard Library",
        "ring/third_party/fiat/LICENSE",
        "https://crates.io/api/v1/crates/selectors/0.41.0/download",
        "https://crates.io/api/v1/crates/option-ext/0.2.0/download",
    ] {
        assert!(cargo.contains(marker), "Missing {marker}");
    }
    fixture.metadata.packages.reverse();
    assert_eq!(fixture.cargo()?, cargo);
    let manifest = fixture
        .temp
        .path()
        .join(windows_packages::WINDOWS)
        .join("Cargo.toml");
    write(&manifest, "local fixture")?;
    assert!(
        fixture
            .cargo()
            .unwrap_err()
            .to_string()
            .contains("Incomplete local Cargo resolution")
    );
    fixture.metadata.packages.push(Package {
        name: "stream-io-windows".into(),
        version: "0.1.0".into(),
        license: None,
        source: None,
        manifest_path: manifest,
    });
    assert_eq!(fixture.cargo()?, cargo);
    let npm = web(fixture.temp.path(), &fixture.temp.path().join(LAPTOP))?;
    assert!(npm.contains("Project Nayuki"));
    assert!(npm.contains("Original react-dom text"));
    assert!(npm.contains("Original tailwindcss text"));
    let runtime = runtime(
        fixture.temp.path(),
        &Environment::new(),
        &fixture.compiler,
        &mut |command, output| fixture.tool(command, output),
    )?;
    for marker in [
        "Rust & contributors",
        "Rust license LLVM-exception",
        "Inno Setup License",
    ] {
        assert!(runtime.contains(marker), "Missing {marker}");
    }
    Ok(())
}

#[test]
fn pnpm_notices_require_the_complete_locked_production_graph() -> Result<()> {
    let fixture = Fixture::new()?;
    let work = fixture.temp.path();
    let ui = work.join(LAPTOP);
    let modules = ui.join("node_modules");
    let package = |name| {
        json!({
            "from": name,
            "version": "1.0.0",
            "path": modules.join(name),
        })
    };
    let mut dom = package("react-dom");
    dom["dependencies"] = json!({"scheduler": package("scheduler"), "react": package("react")});
    let mut graph = json!([{"dependencies": {
        "react-dom": dom,
        "qrcode.react": package("qrcode.react"),
        "react": package("react"),
    }}]);
    let web = |graph: &Value| pnpm_web(work, &ui, &serde_json::to_vec(graph)?);
    let reviewed = web(&graph)?;
    assert!(reviewed.contains("Original scheduler text"));
    assert!(reviewed.contains("Original rollup text"));
    assert!(reviewed.contains("Project Nayuki"));

    graph[0]["dependencies"]["react-dom"]["optionalDependencies"] =
        json!({"extra": package("extra")});
    assert!(
        web(&graph)
            .unwrap_err()
            .to_string()
            .contains("Review changed frontend dependencies")
    );
    graph[0]["dependencies"]["react-dom"]
        .as_object_mut()
        .unwrap()
        .remove("optionalDependencies");

    graph[0]["dependencies"]["react-dom"]["dependencies"]["scheduler"]["version"] = json!("2.0.0");
    assert!(
        web(&graph)
            .unwrap_err()
            .to_string()
            .contains("Wrong frontend package scheduler")
    );
    fs::remove_dir_all(modules.join("scheduler"))?;
    assert!(web(&graph).is_err());
    Ok(())
}

#[test]
fn rejects_unreviewed_registry_loader_npm_and_runtime_inputs() -> Result<()> {
    let mut fixture = Fixture::new()?;
    let loader = fixture
        .temp
        .path()
        .join("registry/webview2-com-sys/x64/WebView2LoaderStatic.lib");
    let original = fs::read(&loader)?;
    fs::write(&loader, b"changed")?;
    assert!(
        fixture
            .cargo()
            .unwrap_err()
            .to_string()
            .contains("WebView2 loader")
    );
    fs::write(loader, original)?;
    let crate_ = fixture
        .metadata
        .packages
        .iter_mut()
        .find(|p| p.name == "ring")
        .unwrap();
    crate_.source = Some("git+https://example.invalid".into());
    assert!(
        fixture
            .cargo()
            .unwrap_err()
            .to_string()
            .contains("Unknown registry")
    );
    let ui = fixture.temp.path().join(LAPTOP);
    let lock = ui.join("package-lock.json");
    let mut data: Value = serde_json::from_slice(&fs::read(&lock)?)?;
    data["packages"]["node_modules/react"]["version"] = json!("2.0.0");
    fs::write(lock, serde_json::to_vec(&data)?)?;
    assert!(
        web(fixture.temp.path(), &ui)
            .unwrap_err()
            .to_string()
            .contains("Wrong frontend package")
    );
    fs::write(
        fixture.compiler.with_file_name("license.txt"),
        b"Inno Setup License",
    )?;
    assert!(
        runtime(
            fixture.temp.path(),
            &Environment::new(),
            &fixture.compiler,
            &mut |command, output| fixture.tool(command, output)
        )
        .unwrap_err()
        .to_string()
        .contains("Unexpected Inno")
    );
    Ok(())
}

#[test]
fn rejects_missing_wrong_local_and_unreviewed_nested_notices() -> Result<()> {
    let mut fixture = Fixture::new()?;
    let root = fixture.temp.path();
    let local = fixture
        .metadata
        .packages
        .iter_mut()
        .find(|p| p.name == "stream-io-native-session")
        .unwrap();
    let selected = local.manifest_path.clone();
    let alternative = root.join(windows_packages::LEGACY_HOST).join("Cargo.toml");
    write(&alternative, "wrong local package")?;
    local.manifest_path = alternative;
    assert!(
        fixture
            .cargo()
            .unwrap_err()
            .to_string()
            .contains("Unknown path dependency")
    );
    let local = fixture
        .metadata
        .packages
        .iter_mut()
        .find(|p| p.name == "stream-io-native-session")
        .unwrap();
    local.manifest_path = selected;
    local.name = "unexpected-path".into();
    assert!(
        fixture
            .cargo()
            .unwrap_err()
            .to_string()
            .contains("Unknown path dependency")
    );
    fixture
        .metadata
        .packages
        .retain(|p| p.name != "unexpected-path");
    assert!(
        fixture
            .cargo()
            .unwrap_err()
            .to_string()
            .contains("Incomplete local Cargo resolution")
    );

    let mut fixture = Fixture::new()?;
    let root = fixture.temp.path();
    let nested = root.join("registry/ring/src/polyfill/once_cell/LICENSE-MIT");
    fs::write(&nested, "")?;
    assert!(
        fixture
            .cargo()
            .unwrap_err()
            .to_string()
            .contains("Malformed notice")
    );
    fs::remove_file(&nested)?;
    assert!(
        fixture
            .cargo()
            .unwrap_err()
            .to_string()
            .contains("Missing or invalid notice")
    );

    write(&nested, "ring/src/polyfill/once_cell/LICENSE-MIT")?;
    let package = fixture
        .metadata
        .packages
        .iter_mut()
        .find(|p| p.name == "webview2-com-sys")
        .unwrap();
    package.version = "0.39.2".into();
    let error = fixture.cargo().unwrap_err();
    assert!(format!("{error:#}").contains("Review missing license text"));

    fs::write(
        fixture
            .toolchain
            .join("share/doc/rust/COPYRIGHT-library.html"),
        "<html>truncated",
    )?;
    let error = runtime(
        root,
        &Environment::new(),
        &fixture.compiler,
        &mut |command, output| fixture.tool(command, output),
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Missing Rust standard library notices")
    );
    let ui = root.join(LAPTOP);
    let lock = ui.join("package-lock.json");
    let mut data: Value = serde_json::from_slice(&fs::read(&lock)?)?;
    data["packages"]["node_modules/new"] = json!({});
    fs::write(lock, serde_json::to_vec(&data)?)?;
    assert!(
        web(root, &ui)
            .unwrap_err()
            .to_string()
            .contains("Review changed frontend dependencies")
    );
    Ok(())
}
