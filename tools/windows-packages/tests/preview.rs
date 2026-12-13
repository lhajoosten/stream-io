use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read};
use std::path::Path;
use std::process::Command;

use anyhow::{Result, bail};
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};
use windows_packages::build::{package, source_inputs};
use windows_packages::preview::{Assets, Files, Preview, Role, archive, asset_slices, verify};
use windows_packages::release::{check_landing, publish, validate_dispatch};
use windows_packages::{
    CHECKSUMS, HOST, LAPTOP, LEGACY_HOST, LEGACY_LAPTOP, REPOSITORY, SourceCrates, TARGET,
    checksums, digest, git, laptop_inputs, source_crates,
};
use zip::ZipArchive;

const NOTICES: &[u8] = b"Third-party notices\nrustls 1";

fn image(name: &str) -> Vec<u8> {
    let mut bytes = vec![0; 512];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[60..64].copy_from_slice(&64u32.to_le_bytes());
    bytes[64..70].copy_from_slice(b"PE\0\0\x64\x86");
    for (offset, value) in [
        (84, 240u16),
        (86, 2),
        (88, 0x20b),
        (156, if name == "stream-io-host.exe" { 3 } else { 2 }),
    ] {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }
    bytes
}

fn binaries(role: Role) -> Files {
    role.programs()
        .iter()
        .map(|&name| (name.into(), image(name)))
        .collect()
}

fn package_file(data: &[u8], name: &str) -> Result<Vec<u8>> {
    let mut zip = ZipArchive::new(Cursor::new(data))?;
    let mut file = Vec::new();
    zip.by_name(name)?.read_to_end(&mut file)?;
    Ok(file)
}

struct Fixture {
    folder: TempDir,
    preview: Preview,
    assets: Assets,
    checksum: String,
}

impl Fixture {
    fn new() -> Result<Self> {
        let preview = Preview {
            tag: "v1.2.3".into(),
            revision: "a".repeat(40),
            tools: "b".repeat(40),
            run: "42".into(),
            license: b"License".into(),
            host_lock: digest(b"host"),
            client_lock: digest(b"client"),
            crates: SourceCrates {
                host: HOST.into(),
                client: format!("{LAPTOP}/src-tauri"),
            },
        };
        let mut fixture = Self {
            folder: tempdir()?,
            preview,
            assets: Vec::new(),
            checksum: String::new(),
        };
        for role in Role::ALL {
            let files = fixture
                .preview
                .files(role, binaries(role), NOTICES.into())?;
            fixture
                .assets
                .push((fixture.preview.filename(role), archive(&files)?));
        }
        fixture.save()?;
        Ok(fixture)
    }

    fn save(&mut self) -> Result<()> {
        for (name, data) in &self.assets {
            fs::write(self.folder.path().join(name), data)?;
        }
        let sums = checksums(asset_slices(&self.assets));
        fs::write(self.folder.path().join(CHECKSUMS), &sums)?;
        self.checksum = digest(&sums);
        Ok(())
    }

    fn publish(&self, api: &mut FakeGithub) -> Result<()> {
        publish(
            &mut |path, data| api.call(path, data),
            &self.preview,
            17,
            &self.checksum,
            self.folder.path(),
        )
    }
}

struct FakeGithub {
    release: Value,
    reference: Value,
    assets: Vec<Value>,
    posts: Vec<String>,
    move_after_post: bool,
}

impl FakeGithub {
    fn new(preview: &Preview) -> Self {
        Self {
            release: json!({
                "id": 17, "tag_name": preview.tag, "name": preview.tag, "draft": false,
                "prerelease": false, "immutable": false, "target_commitish": preview.revision,
            }),
            reference: json!({
                "ref": format!("refs/tags/{}", preview.tag),
                "object": {"type": "commit", "sha": preview.revision},
            }),
            assets: Vec::new(),
            posts: Vec::new(),
            move_after_post: false,
        }
    }

    fn asset(name: &str, data: &[u8]) -> Value {
        json!({
            "name": name, "size": data.len(), "state": "uploaded",
            "digest": format!("sha256:{}", digest(data)),
        })
    }

    fn call(&mut self, path: &str, data: Option<&[u8]>) -> Result<Value> {
        if let Some(data) = data {
            let Some(name) = path.strip_prefix("releases/17/assets?name=") else {
                bail!("Unexpected write endpoint: {path}");
            };
            self.posts.push(name.into());
            let item = Self::asset(name, data);
            self.assets.push(item.clone());
            if self.move_after_post {
                self.reference["object"]["sha"] = json!("c".repeat(40));
            }
            return Ok(item);
        }
        Ok(match path {
            "releases/tags/v1.2.3" => self.release.clone(),
            "git/ref/tags/v1.2.3" => self.reference.clone(),
            "releases/17/assets?per_page=100&page=1" => json!(self.assets),
            _ => bail!("Unexpected read endpoint: {path}"),
        })
    }
}

#[test]
fn legacy_archive_bytes_and_pairing_guides() -> Result<()> {
    let fixture = Fixture::new()?;
    // Generated with the Python Preview/archive/checksums at c4ce7dc using the same synthetic inputs.
    assert_eq!(
        fixture.checksum,
        "a4e9b89f702d06a895c8a9861b088a7fd4e9116548a41144718e132b7739c4d1"
    );
    assert_eq!(
        verify(&fixture.preview, fixture.folder.path(), &fixture.checksum)?.len(),
        3
    );
    for (_, data) in &fixture.assets {
        let readme = String::from_utf8(package_file(data, "README.txt")?)?;
        let guide = readme.split_whitespace().collect::<Vec<_>>().join(" ");
        for obsolete in [
            "Approve or revoke pairing",
            "Approve or recover pairing",
            "OpenSSL",
            "certificate",
            "fingerprint",
        ] {
            assert!(
                !guide
                    .to_ascii_lowercase()
                    .contains(&obsolete.to_ascii_lowercase())
            );
        }
        for required in [
            "require an existing pair approved on both devices",
            "do not include First Run",
            "use First Run from the same reviewed revision on both devices",
            &format!("/blob/{}/{HOST}/WINDOWS-LAB.md", fixture.preview.revision),
            "Choose No to keep the pairing",
            "Native session (no media) > Refresh local pairing",
            "Pairing instructions and recovery",
            "Rename this PC changes only the local display name",
            "PC availability unchecked",
            "starts idle",
            "disconnect first and wait for all laptop sessions to end",
            "No is the default",
            "revokes approval on this laptop only",
            "clears the local name",
            "From \"Approval saved here\", choose Yes to review revocation",
            "revoke on both devices and use First Run with a fresh code",
        ] {
            assert!(guide.contains(required), "Missing {required}");
        }
        let ordered = [
            "Wait for laptop",
            "60 seconds",
            "Connect to paired gaming PC",
            "Disconnect",
            "Forget this PC",
        ];
        assert!(
            ordered
                .map(|word| guide.find(word).unwrap())
                .windows(2)
                .all(|pair| pair[0] < pair[1])
        );
    }
    Ok(())
}

#[test]
fn only_three_assets_identical_retry_and_resume() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut api = FakeGithub::new(&fixture.preview);
    let mut expected = [
        fixture.preview.filename(Role::Host),
        fixture.preview.filename(Role::Client),
        CHECKSUMS.into(),
    ]
    .to_vec();
    fixture.publish(&mut api)?;
    assert_eq!(api.posts, expected);
    fixture.publish(&mut api)?;
    assert_eq!(api.posts, expected);
    api.assets.pop();
    expected.push(CHECKSUMS.into());
    fixture.publish(&mut api)?;
    assert_eq!(api.posts, expected);
    Ok(())
}

#[test]
fn preflight_rejects_conflicts_before_upload() -> Result<()> {
    let fixture = Fixture::new()?;
    let sums = fs::read(fixture.folder.path().join(CHECKSUMS))?;
    for (field, invalid) in [
        ("digest", json!(format!("sha256:{}", "0".repeat(64)))),
        ("state", json!("starter")),
        ("name", json!(CHECKSUMS.to_lowercase())),
        ("name", json!("SHA256SUMſ.txt")),
        ("digest", Value::Null),
    ] {
        let mut api = FakeGithub::new(&fixture.preview);
        let mut asset = FakeGithub::asset(CHECKSUMS, &sums);
        asset[field] = invalid;
        api.assets = vec![asset];
        assert!(fixture.publish(&mut api).is_err());
        assert!(api.posts.is_empty());
    }
    Ok(())
}

#[test]
fn release_changes_fail_before_upload_or_stop_between_uploads() -> Result<()> {
    let fixture = Fixture::new()?;
    for (field, invalid) in [
        ("id", json!(18)),
        ("immutable", json!(true)),
        ("draft", json!(true)),
        ("prerelease", json!(true)),
        ("tag_name", json!("v2.0.0")),
        ("target_commitish", json!("b".repeat(40))),
    ] {
        let mut api = FakeGithub::new(&fixture.preview);
        api.release[field] = invalid;
        assert!(fixture.publish(&mut api).is_err());
        assert!(api.posts.is_empty());
    }
    let mut api = FakeGithub::new(&fixture.preview);
    api.reference["object"]["sha"] = json!("b".repeat(40));
    assert!(fixture.publish(&mut api).is_err());
    assert!(api.posts.is_empty());
    let mut api = FakeGithub::new(&fixture.preview);
    api.move_after_post = true;
    assert!(fixture.publish(&mut api).is_err());
    assert_eq!(api.posts, [fixture.preview.filename(Role::Host)]);
    Ok(())
}

#[test]
fn tampering_with_recomputed_hashes_still_fails() -> Result<()> {
    let mut fixture = Fixture::new()?;
    let host = "stream-io-host.exe";
    let canonical = fixture
        .preview
        .files(Role::Host, binaries(Role::Host), NOTICES.into())?;
    for (name, contents) in [
        ("../key.pem", b"private".to_vec()),
        ("other.pdb", b"debug".to_vec()),
        (host, b"bad".to_vec()),
        (host, [image(host), b"changed".to_vec()].concat()),
        (host, image("stream-io-pair.exe")),
        ("BUILD.json", b"{}".to_vec()),
        ("THIRD-PARTY-NOTICES.txt", Vec::new()),
        ("LICENSE.md", Vec::new()),
    ] {
        let mut files = canonical.clone();
        files.insert(name.into(), contents);
        fixture.assets[0].1 = archive(&files)?;
        fixture.save()?;
        let mut api = FakeGithub::new(&fixture.preview);
        assert!(
            fixture.publish(&mut api).is_err(),
            "Accepted tampering with {name}"
        );
        assert!(api.posts.is_empty());
    }
    let mut changed_metadata = archive(&canonical)?;
    changed_metadata[12] ^= 1;
    fixture.assets[0].1 = changed_metadata;
    fixture.save()?;
    assert!(verify(&fixture.preview, fixture.folder.path(), &fixture.checksum).is_err());
    Ok(())
}

#[test]
fn reject_arm64_and_signed_candidates() -> Result<()> {
    let fixture = Fixture::new()?;
    let name = "stream-io-laptop-shell.exe";
    for (offset, word) in [(68, 0xaa64u16), (88 + 144, 1)] {
        let mut data = image(name);
        data[offset..offset + 2].copy_from_slice(&word.to_le_bytes());
        assert!(
            fixture
                .preview
                .files(Role::Client, [(name.into(), data)].into(), NOTICES.into())
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn reject_bad_provenance_and_transfers() -> Result<()> {
    let mut fixture = Fixture::new()?;
    let mut variants = [(); 4].map(|()| fixture.preview.clone());
    variants[0].tools = "c".repeat(40);
    variants[1].run = "43".into();
    variants[2].revision = "d".repeat(40);
    variants[3].tag = "v1.2.4".into();
    for variant in variants {
        assert!(verify(&variant, fixture.folder.path(), &fixture.checksum).is_err());
    }
    assert!(verify(&fixture.preview, fixture.folder.path(), &"0".repeat(64)).is_err());
    let mut api = FakeGithub::new(&fixture.preview);
    for (name, contents) in [
        (CHECKSUMS, b"bad".as_slice()),
        (&fixture.preview.filename(Role::Host), b"tampered"),
        ("pair.next", b"bad"),
    ] {
        fs::write(fixture.folder.path().join(name), contents)?;
        assert!(fixture.publish(&mut api).is_err());
        fixture.save()?;
    }
    assert!(api.posts.is_empty());
    Ok(())
}

#[test]
fn dispatch_requires_protected_main_and_upload_opt_in() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut values = BTreeMap::from([
        ("GITHUB_EVENT_NAME", "workflow_dispatch"),
        ("GITHUB_REPOSITORY", REPOSITORY),
        ("GITHUB_REF", "refs/heads/main"),
        ("GITHUB_REF_PROTECTED", "true"),
        ("DEFAULT_BRANCH", "main"),
        ("TAG", fixture.preview.tag.as_str()),
        ("SOURCE_SHA", fixture.preview.revision.as_str()),
        ("PUBLISH", "no"),
        ("OPT_IN", ""),
    ]);
    let validate = |values: &BTreeMap<&str, &str>, publishing| {
        validate_dispatch(|key| Ok(values[key].to_owned()), publishing)
    };
    assert_eq!(
        validate(&values, false)?,
        (
            fixture.preview.tag.clone(),
            fixture.preview.revision.clone()
        )
    );
    values.insert("PUBLISH", "yes");
    assert!(validate(&values, false).is_err());
    values.insert("OPT_IN", "true");
    validate(&values, true)?;
    for (key, invalid) in [
        ("GITHUB_REF", "refs/heads/Main"),
        ("GITHUB_REF_PROTECTED", "false"),
        ("DEFAULT_BRANCH", "dev"),
        ("GITHUB_EVENT_NAME", "pull_request"),
        ("GITHUB_REPOSITORY", "other/repo"),
        ("OPT_IN", ""),
        ("PUBLISH", "no"),
        ("PUBLISH", "invalid"),
        ("SOURCE_SHA", "main"),
        ("TAG", "v1.02.3"),
        ("TAG", "v1.2.3/../ref"),
    ] {
        let old = values.insert(key, invalid).unwrap();
        assert!(validate(&values, true).is_err());
        values.insert(key, old);
    }
    Ok(())
}

fn write(path: &Path, data: impl AsRef<[u8]>) -> Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, data)?;
    Ok(())
}

fn commit(root: &Path) -> Result<String> {
    git(root, &["add", "."])?;
    git(
        root,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "-m",
            "synthetic",
        ],
    )?;
    Ok(String::from_utf8(git(root, &["rev-parse", "HEAD"])?)?
        .trim()
        .to_owned())
}

#[test]
fn require_exactly_one_tracked_host() -> Result<()> {
    let root = tempdir()?;
    git(root.path(), &["init", "-q", "-b", "main"])?;
    write(
        &root.path().join(LAPTOP).join("src-tauri/Cargo.toml"),
        b"fixture",
    )?;
    let sha = commit(root.path())?;
    assert!(
        source_crates(root.path(), &sha)
            .unwrap_err()
            .to_string()
            .contains("one tracked host crate")
    );
    for host in [HOST, LEGACY_HOST] {
        write(&root.path().join(host).join("Cargo.toml"), b"fixture")?;
    }
    let sha = commit(root.path())?;
    assert!(
        source_crates(root.path(), &sha)
            .unwrap_err()
            .to_string()
            .contains("one tracked host crate")
    );
    Ok(())
}

#[test]
fn rehearse_mock_windows_build_for_all_tracked_layouts() -> Result<()> {
    for (host, app, native) in [
        (LEGACY_HOST, LEGACY_LAPTOP, false),
        (LEGACY_HOST, LEGACY_LAPTOP, true),
        (LEGACY_HOST, LAPTOP, true),
        (HOST, LAPTOP, true),
    ] {
        rehearse(host, app, native)?;
    }
    Ok(())
}

fn rehearse(host: &str, app: &str, native: bool) -> Result<()> {
    let workspace = tempdir()?;
    let root = workspace.path();
    let source = root.join("source");
    fs::create_dir(&source)?;
    git(&source, &["init", "-q", "-b", "main"])?;
    write(&source.join("LICENSE.md"), "License")?;
    let crates = SourceCrates {
        host: host.into(),
        client: format!("{app}/src-tauri"),
    };
    for role in Role::ALL {
        let path = role.crate_path(&crates);
        write(&source.join(path).join("Cargo.toml"), b"manifest")?;
        write(
            &source.join(path).join("Cargo.lock"),
            format!("locked {} at {path}", role.name()),
        )?;
    }
    if native {
        write(
            &source.join(app).join("vite.native.config.ts"),
            b"tracked builder",
        )?;
    }
    let parent = commit(&source)?;
    write(
        &source.join(".rolling-release/review.json"),
        serde_json::to_vec(&json!({
            "source": parent, "repository": REPOSITORY, "branch": "main", "version": "1.2.3",
        }))?,
    )?;
    let sha = commit(&source)?;
    git(root, &["clone", "-q", "source", "tools-revision"])?;
    let tools = root.join("tools-revision");
    write(&tools.join("LICENSE.md"), "Different workflow license")?;
    if host == LEGACY_HOST {
        fs::create_dir_all(tools.join(HOST).parent().unwrap())?;
        git(&tools, &["mv", host, HOST])?;
        write(
            &source.join(HOST).join("Cargo.toml"),
            "wrong untracked manifest",
        )?;
    }
    write(
        &tools.join(HOST).join("Cargo.lock"),
        "Different tools host lock",
    )?;
    if app == LEGACY_LAPTOP {
        fs::create_dir_all(tools.join(LAPTOP).parent().unwrap())?;
        git(&tools, &["mv", app, LAPTOP])?;
        if !native {
            write(
                &source.join(app).join("vite.native.config.ts"),
                "untracked builder",
            )?;
        }
        write(
            &source.join(LAPTOP).join("src-tauri/Cargo.toml"),
            "wrong untracked manifest",
        )?;
    }
    write(
        &tools.join(LAPTOP).join("src-tauri/Cargo.lock"),
        "Different tools client lock",
    )?;
    let main = commit(&tools)?;
    check_landing(&tools, "v1.2.3", &sha, &main)?;
    for (tag, revision) in [
        ("v1.2.3", main.as_str()),
        ("v1.2.3", &"0".repeat(40)),
        ("v1.2.4", &sha),
    ] {
        assert!(check_landing(&tools, tag, revision, &main).is_err());
    }
    assert_eq!(laptop_inputs(&source, &sha)?, (app, native));
    assert_eq!(laptop_inputs(&tools, &main)?.0, LAPTOP);
    assert_eq!(source_crates(&tools, &sha)?, crates);
    assert_eq!(source_crates(&tools, &main)?.host, HOST);
    assert!(source_inputs(&source, &main).is_err());

    let command = Command::new(env!("CARGO_BIN_EXE_windows-packages"))
        .current_dir(root)
        .env("SOURCE_SHA", &sha)
        .env("GITHUB_OUTPUT", "outputs")
        .arg("source-inputs")
        .output()?;
    assert!(
        command.status.success(),
        "{}",
        String::from_utf8_lossy(&command.stderr)
    );
    assert_eq!(
        fs::read_to_string(root.join("outputs"))?,
        format!(
            "laptop={app}\ngenerate_native={}\n",
            if native { "yes" } else { "no" }
        )
    );

    let dependency = root.join("crate");
    write(&dependency.join("LICENSE-MIT"), "Example notice\r\n")?;
    let metadata = serde_json::to_vec(&json!({"packages": [{
        "name": "rustls", "version": "1", "license": "MIT",
        "source": "registry+https://github.com/rust-lang/crates.io-index",
        "manifest_path": dependency.join("Cargo.toml"),
    }]}))?;
    let mut dumps = 0;
    let mut runner = |command: &mut Command, capture: bool| -> Result<Vec<u8>> {
        let args: Vec<_> = command
            .get_args()
            .map(|value| value.to_str().unwrap())
            .collect();
        if command.get_program() == "dumpbin.exe" {
            assert!(!capture);
            assert_eq!(args[0], "/dependents");
            assert!(Path::new(args[1]).is_file());
            dumps += 1;
            return Ok(Vec::new());
        }
        assert_eq!(command.get_program(), "cargo");
        let role = if command.get_current_dir() == Some(&source.join(&crates.host)) {
            Role::Host
        } else {
            Role::Client
        };
        assert_eq!(
            command.get_current_dir(),
            Some(source.join(role.crate_path(&crates)).as_path())
        );
        let mut features = vec!["--no-default-features"];
        if role == Role::Client {
            features.extend(["--features", "native-session"]);
        }
        match args[0] {
            "fetch" => {
                assert!(!capture);
                assert_eq!(args, ["fetch", "--locked", "--target", TARGET]);
            }
            "metadata" => {
                assert!(capture);
                let mut expected = vec![
                    "metadata",
                    "--frozen",
                    "--format-version",
                    "1",
                    "--filter-platform",
                    TARGET,
                ];
                expected.extend(features);
                assert_eq!(args, expected);
                return Ok(metadata.clone());
            }
            "build" => {
                assert!(!capture);
                let target = args[4];
                let mut expected = vec![
                    "build",
                    "--frozen",
                    "--release",
                    "--target-dir",
                    target,
                    "--target",
                    TARGET,
                ];
                expected.extend(features);
                let directory = Path::new(target).join(TARGET).join("release");
                for name in role.programs() {
                    expected.extend(["--bin", name.trim_end_matches(".exe")]);
                    write(&directory.join(name), image(name))?;
                }
                assert_eq!(args, expected);
                for name in [
                    "identity-key.der",
                    "stream-io-setup-test.exe",
                    "app.pdb",
                    "probe.exe",
                ] {
                    write(&directory.join(name), "excluded")?;
                }
            }
            _ => bail!("Unexpected build command: {command:?}"),
        }
        Ok(Vec::new())
    };
    let preview = Preview::from_revision(&source, "v1.2.3", &sha, &main, "42")?;
    let checksum = package(root, root, &preview, &mut runner)?;
    assert_eq!(dumps, 3);

    let publisher = Preview::from_revision(&tools, "v1.2.3", &sha, &main, "42")?;
    let assets = verify(&publisher, &root.join("downloads"), &checksum)?;
    for (role, (_, data)) in Role::ALL.into_iter().zip(&assets) {
        assert!(
            String::from_utf8(package_file(data, "THIRD-PARTY-NOTICES.txt")?)?
                .contains("Example notice\n")
        );
        assert_eq!(package_file(data, "LICENSE.md")?, b"License");
        let readme = String::from_utf8(package_file(data, "README.txt")?)?;
        for required in [
            "No video",
            "LICENSE.md",
            "brand assets",
            "THIRD-PARTY-NOTICES.txt",
            &format!("/blob/{sha}/{host}/WINDOWS-LAB.md"),
        ] {
            assert!(readme.contains(required));
        }
        assert!(!data.windows(8).any(|bytes| bytes == b"excluded"));
        let record: Value = serde_json::from_slice(&package_file(data, "BUILD.json")?)?;
        let lock = format!("locked {} at {}", role.name(), role.crate_path(&crates));
        assert_eq!(record["cargo_lock_sha256"], digest(lock.as_bytes()));
    }
    fs::rename(root.join("downloads"), tools.join("downloads"))?;
    let verify_cli = |checksum: &str, workflow_sha: &str, tools_sha: Option<&str>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_windows-packages"));
        command
            .current_dir(&tools)
            .arg("verify")
            .env("TAG", "v1.2.3")
            .env("SOURCE_SHA", &sha)
            .env("GITHUB_SHA", workflow_sha)
            .env("GITHUB_RUN_ID", "42")
            .env("CHECKSUM_SHA256", checksum);
        match tools_sha {
            Some(tools_sha) => command.env("PACKAGING_TOOLS_SHA", tools_sha),
            None => command.env_remove("PACKAGING_TOOLS_SHA"),
        };
        command.output()
    };
    for output in [
        verify_cli(&checksum, &main, None)?,
        verify_cli(&checksum, &sha, Some(&main))?,
    ] {
        assert!(
            output.status.success(),
            "Verify failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    assert!(!verify_cli(&checksum, &main, Some(&sha))?.status.success());
    assert!(!verify_cli(&"0".repeat(64), &main, None)?.status.success());

    let mut api = FakeGithub::new(&publisher);
    let id = windows_packages::release::release_id(
        &mut |path, body| api.call(path, body),
        "v1.2.3",
        &sha,
        true,
        None,
    )?;
    assert_eq!(id, 17);
    assert!(api.posts.is_empty());
    publish(
        &mut |path, body| api.call(path, body),
        &publisher,
        id,
        &checksum,
        &tools.join("downloads"),
    )?;
    assert_eq!(
        api.posts,
        assets
            .iter()
            .map(|(name, _)| name.clone())
            .collect::<Vec<_>>()
    );
    Ok(())
}
