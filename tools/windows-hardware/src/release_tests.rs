use std::collections::BTreeMap;

use serde_json::json;
use windows_packages::release::append_assets;
use windows_packages::{LEGACY_HOST, LEGACY_LAPTOP};

use super::*;

struct History {
    root: tempfile::TempDir,
    env: BTreeMap<&'static str, String>,
    event: Value,
    revision: String,
}

impl History {
    fn new() -> Result<Self> {
        let root = tempfile::tempdir()?;
        let path = root.path();
        git(path, &["init", "-qb", "main"])?;
        git(path, &["config", "user.name", "Test"])?;
        git(path, &["config", "user.email", "test@example.invalid"])?;
        git(path, &["config", "commit.gpgsign", "false"])?;
        for name in [
            "tools/windows-hardware/build.py".to_owned(),
            format!("{LEGACY_HOST}/Cargo.toml"),
            format!("{LEGACY_LAPTOP}/src-tauri/Cargo.toml"),
        ] {
            let path = path.join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, "fixture")?;
        }
        let base = Self::commit(path)?;
        fs::create_dir(path.join(".rolling-release"))?;
        fs::write(
            path.join(REVIEW),
            serde_json::to_vec(&json!({
                "version": "1.2.3", "repository": REPOSITORY, "branch": "main", "source": base,
            }))?,
        )?;
        let revision = Self::commit(path)?;
        fs::write(path.join("ordinary"), b"merge")?;
        let main = Self::commit(path)?;
        let env = BTreeMap::from([
            ("GITHUB_EVENT_NAME", "workflow_run".into()),
            ("GITHUB_REPOSITORY", REPOSITORY.into()),
            ("GITHUB_REF", "refs/heads/main".into()),
            ("GITHUB_REF_PROTECTED", "true".into()),
            ("GITHUB_SHA", main),
        ]);
        let event = json!({
            "action": "completed", "repository": {"full_name": REPOSITORY, "default_branch": "main"},
            "workflow_run": {
                "event": "push", "conclusion": "success", "head_sha": revision,
                "head_branch": "main", "head_repository": {"full_name": REPOSITORY},
                "path": ".github/workflows/rolling-release.yaml",
            },
        });
        Ok(Self {
            root,
            env,
            event,
            revision,
        })
    }

    fn commit(root: &Path) -> Result<String> {
        git(root, &["add", "."])?;
        git(root, &["commit", "-qm", "fixture"])?;
        Ok(String::from_utf8(git(root, &["rev-parse", "HEAD"])?)?
            .trim()
            .to_owned())
    }

    fn select(&self, publishing: bool) -> Result<Option<Selection>> {
        select(
            self.root.path(),
            &|key| self.env.get(key).cloned().context("missing env"),
            &self.event,
            publishing,
        )
    }
}

#[test]
fn rehearsal_requires_same_repository_exact_head_and_main_base() -> Result<()> {
    let mut history = History::new()?;
    let head = &history.env["GITHUB_SHA"];
    history.event["pull_request"] = json!({
        "head": {"repo": {"full_name": REPOSITORY}, "sha": head,
            "ref": "refactor/finish-language-consolidation"},
        "base": {"ref": "main"},
    });
    let head = head.clone();
    history
        .env
        .insert("GITHUB_EVENT_NAME", "pull_request".into());
    let selected = history.select(false)?.context("missing rehearsal")?;
    assert_eq!(selected.revision, head);
    assert_eq!(selected.tag, format!("hardware-preview-{}", &head[..12]));
    assert!(history.select(true).is_err());
    let event = history.event.clone();
    for (field, value) in [
        ("/pull_request/head/ref", json!("unlisted")),
        (
            "/pull_request/head/repo/full_name",
            json!("other/stream-io"),
        ),
        ("/pull_request/base/ref", json!("o001/game-audio")),
        ("/pull_request/head/sha", json!(history.revision)),
    ] {
        history.event = event.clone();
        *history.event.pointer_mut(field).unwrap() = value;
        assert!(history.select(false).is_err(), "{field}");
    }
    history.event = event;
    history.event["pull_request"]["head"]["ref"] = json!("o001/panel120");
    assert_eq!(history.select(false)?.unwrap().tag, DESKTOP_RC);
    Ok(())
}

#[test]
fn publication_requires_protected_default_main_and_rolling_release_landing() -> Result<()> {
    let mut history = History::new()?;
    assert_eq!(
        history.select(true)?.unwrap(),
        Selection {
            tag: "v1.2.3".into(),
            revision: history.revision.clone()
        }
    );
    let original = history.event.clone();
    for (field, value) in [
        ("/workflow_run/conclusion", json!("failure")),
        ("/workflow_run/path", json!(".github/workflows/another.yml")),
        ("/workflow_run/event", json!("workflow_dispatch")),
        (
            "/workflow_run/head_repository/full_name",
            json!("other/stream-io"),
        ),
        ("/workflow_run/head_branch", json!("side")),
        ("/repository/default_branch", json!("side")),
        ("/action", json!("requested")),
    ] {
        history.event = original.clone();
        *history.event.pointer_mut(field).unwrap() = value;
        assert!(history.select(false).is_err(), "{field}");
    }
    history.event = original;
    history.env.insert("GITHUB_REF_PROTECTED", "false".into());
    assert!(history.select(false).is_err());
    history.env.insert("GITHUB_REF_PROTECTED", "true".into());
    let latest = history.env["GITHUB_SHA"].clone();
    history.event["workflow_run"]["head_sha"] = json!(latest);
    assert_eq!(history.select(false)?, None);
    assert!(history.select(true).is_err());

    history
        .env
        .insert("GITHUB_EVENT_NAME", "workflow_dispatch".into());
    history.event["inputs"] =
        json!({"tag": "v1.2.3", "revision": history.revision, "publish": "false"});
    assert!(history.select(false)?.is_some());
    assert!(history.select(true).is_err());
    history.event["inputs"]["publish"] = json!("true");
    assert!(history.select(true)?.is_some());
    history.event["inputs"]["tag"] = json!(DESKTOP_RC);
    assert!(history.select(true).is_err());
    history.event["inputs"]["tag"] = json!("v1.2.3");
    history.event["inputs"]["revision"] = json!(latest);
    assert!(history.select(true).is_err());
    Ok(())
}

fn artifacts(dir: &Path, revision: &str) -> Result<Assets> {
    let mut files = vec![
        ("Stream-IO-Desktop.exe".to_owned(), b"MZhost".to_vec()),
        ("Stream-IO-Laptop.exe".to_owned(), b"MZlaptop".to_vec()),
    ];
    let sums = checksums(asset_slices(&files));
    let mut inventory = format!(
        "Source {revision}\nTag v1.2.3\nTarget {TARGET}\nUnsigned hardware preview\nSHA-256\n"
    );
    for role in Role::ALL {
        for name in role.payload() {
            inventory.push_str(&format!(
                "{}  {}/{name}\n",
                digest(name.as_bytes()),
                role.id()
            ));
        }
    }
    files.extend([
        (INVENTORY.to_owned(), inventory.into_bytes()),
        (CHECKSUMS.to_owned(), sums),
    ]);
    for (name, data) in &files {
        fs::write(dir.join(name), data)?;
    }
    Ok(files)
}

#[test]
fn handoff_binds_exact_files_tag_role_and_checksums() -> Result<()> {
    let revision = "0123456789abcdef0123456789abcdef01234567";
    let root = tempfile::tempdir()?;
    let root = root.path();
    let files = artifacts(root, revision)?;
    let reproduced = verify(root, "v1.2.3", revision)?;
    assert_eq!(reproduced, files);
    // Reference digests from the original Python verifier's payload allowlists.
    assert_eq!(
        digest(&reproduced[2].1),
        "b804a1dae2bf51e61a66828ff4f0a4e7d593077997adae8f2005247569d405a6"
    );
    assert_eq!(
        digest(&checksums(asset_slices(&reproduced))),
        "ce93b7303f93b447053148480bf4a32e1492c285a8208660629e9275e1abee57"
    );
    assert!(verify(root, "v1.2.4", revision).is_err());
    assert!(verify(root, "v1.2.3", &"1".repeat(40)).is_err());

    let inventory = root.join(INVENTORY);
    let original = String::from_utf8(fs::read(&inventory)?)?;
    for entry in [
        "host/video-share-1600-120.exe",
        "laptop/video-decode-1800-120.exe",
    ] {
        fs::write(&inventory, original.replace(entry, "laptop/unexpected.exe"))?;
        assert!(verify(root, "v1.2.3", revision).is_err());
    }
    fs::write(&inventory, original)?;
    fs::write(root.join("Stream-IO-Desktop.exe"), b"MZlaptop")?;
    assert!(verify(root, "v1.2.3", revision).is_err());
    fs::write(root.join("Stream-IO-Desktop.exe"), b"MZhost")?;
    fs::rename(
        root.join("Stream-IO-Laptop.exe"),
        root.join("Stream-IO-Laptop (1).exe"),
    )?;
    assert!(verify(root, "v1.2.3", revision).is_err());
    Ok(())
}

#[test]
fn publisher_checks_author_bytes_and_can_resume_partial_upload() -> Result<()> {
    let history = History::new()?;
    let selection = history.select(true)?.unwrap();
    let downloads = tempfile::tempdir()?;
    let files = artifacts(downloads.path(), &selection.revision)?;
    let assets = verify(downloads.path(), &selection.tag, &selection.revision)?;
    let author = "rolling-release-log[bot]";
    let approved = [author];
    let release = json!({
        "name": selection.tag, "tag_name": selection.tag, "target_commitish": selection.revision,
        "draft": false, "prerelease": false, "immutable": false, "id": 19, "author": {"login": author},
    });
    let reference =
        json!({"ref": "refs/tags/v1.2.3", "object": {"type": "commit", "sha": selection.revision}});
    let mut present = vec![json!({"name": "unrelated.md"})];
    let mut posts = Vec::new();
    let mut fail_second = true;
    let tag_moved = std::cell::Cell::new(false);
    let mut request = |path: &str, body: Option<&[u8]>| -> Result<Value> {
        if let Some(data) = body {
            let name = path
                .strip_prefix("releases/19/assets?name=")
                .context("Unexpected write endpoint")?;
            if fail_second && name == "Stream-IO-Laptop.exe" {
                fail_second = false;
                bail!("simulated transport failure");
            }
            posts.push(name.to_owned());
            if posts.len() == 1 {
                tag_moved.set(true);
            }
            let item = json!({"name": name, "state": "uploaded", "size": data.len(),
                "digest": format!("sha256:{}", digest(data))});
            present.push(item.clone());
            return Ok(item);
        }
        match path {
            "releases/tags/v1.2.3" => Ok(release.clone()),
            "git/ref/tags/v1.2.3" if tag_moved.get() => {
                let mut moved = reference.clone();
                moved["object"]["sha"] = json!(history.env["GITHUB_SHA"]);
                Ok(moved)
            }
            "git/ref/tags/v1.2.3" => Ok(reference.clone()),
            "releases/19/assets?per_page=100&page=1" => Ok(json!(present)),
            _ => bail!("Unexpected read endpoint"),
        }
    };
    let append = |api: &mut windows_packages::release::Api<'_>, authors| {
        append_assets(
            api,
            &selection.tag,
            &selection.revision,
            19,
            asset_slices(&assets),
            Some(authors),
        )
    };
    assert!(append(&mut request, &["wrong-author"]).is_err());
    let moved = append(&mut request, &approved).unwrap_err();
    assert!(moved.to_string().contains("tag is missing or moved"));
    tag_moved.set(false);
    assert!(append(&mut request, &approved).is_err());
    assert!(append(&mut request, &approved).is_ok());
    assert!(append(&mut request, &approved).is_ok());
    assert_eq!(
        posts,
        files.into_iter().map(|(name, _)| name).collect::<Vec<_>>()
    );
    Ok(())
}

#[test]
fn rejects_mutated_handoff_even_with_rewritten_installer_checksums() -> Result<()> {
    let revision = "0123456789abcdef0123456789abcdef01234567";
    let downloads = tempfile::tempdir()?;
    let root = downloads.path();
    let assets = artifacts(root, revision)?;
    let handoff = digest(&checksums(asset_slices(&assets)));
    assert_eq!(verify_handoff(root, "v1.2.3", revision, &handoff)?, assets);
    let installer = "Stream-IO-Desktop.exe";
    fs::write(root.join(installer), b"MZmodified")?;
    assert!(
        verify_handoff(root, "v1.2.3", revision, &handoff)
            .unwrap_err()
            .to_string()
            .contains("checksum mismatch")
    );
    fs::write(
        root.join(CHECKSUMS),
        checksums([
            (installer, b"MZmodified".as_slice()),
            ("Stream-IO-Laptop.exe", &assets[1].1),
        ]),
    )?;
    assert!(
        verify_handoff(root, "v1.2.3", revision, &handoff)
            .unwrap_err()
            .to_string()
            .contains("differs from build")
    );
    Ok(())
}

#[test]
fn unchanged_landing_and_existing_assets_must_be_verified_before_any_post() -> Result<()> {
    let history = History::new()?;
    let selection = history.select(false)?.unwrap();
    let downloads = tempfile::tempdir()?;
    let assets = artifacts(downloads.path(), &selection.revision)?;
    let authors = ["rolling-release-log[bot]", "github-actions[bot]"];
    let valid_release = json!({
        "name": selection.tag, "tag_name": selection.tag, "target_commitish": selection.revision,
        "draft": false, "prerelease": false, "immutable": false, "id": 19,
        "author": {"login": authors[0]},
    });
    let valid_ref =
        json!({"ref": "refs/tags/v1.2.3", "object": {"type": "commit", "sha": selection.revision}});
    let sums = &assets[3].1;
    let valid_asset = json!({"name": CHECKSUMS, "state": "uploaded", "size": sums.len(),
        "digest": format!("sha256:{}", digest(sums))});
    let valid = json!({"release": valid_release, "ref": valid_ref, "assets": [valid_asset]});
    for (field, drift) in [
        ("/release/id", json!(20)),
        ("/release/tag_name", json!("v1.2.4")),
        ("/release/name", json!("v1.2.5")),
        ("/release/target_commitish", json!("main")),
        ("/release/immutable", json!(true)),
        ("/release/draft", json!(true)),
        ("/release/prerelease", json!(true)),
        ("/release/author/login", json!("unexpected")),
        ("/ref/object/type", json!("tag")),
        ("/ref/object/sha", json!(history.env["GITHUB_SHA"])),
        ("/assets/0/state", json!("starter")),
        ("/assets/0/name", json!(CHECKSUMS.to_ascii_lowercase())),
        ("/assets/0/digest", Value::Null),
        (
            "/assets/0/digest",
            json!(format!("sha256:{}", "0".repeat(64))),
        ),
        ("/assets/0/size", json!(1)),
        ("/assets", json!([valid_asset, valid_asset])),
    ] {
        let mut fixture = valid.clone();
        *fixture.pointer_mut(field).unwrap() = drift;
        let mut request = |path: &str, body: Option<&[u8]>| -> Result<Value> {
            assert!(body.is_none(), "Unexpected POST for {field}");
            match path {
                "releases/tags/v1.2.3" => Ok(fixture["release"].clone()),
                "git/ref/tags/v1.2.3" => Ok(fixture["ref"].clone()),
                "releases/19/assets?per_page=100&page=1" => Ok(fixture["assets"].clone()),
                _ => bail!("Unexpected read endpoint"),
            }
        };
        assert!(
            append_assets(
                &mut request,
                &selection.tag,
                &selection.revision,
                19,
                asset_slices(&assets),
                Some(&authors)
            )
            .is_err(),
            "{field}"
        );
    }
    Ok(())
}

#[test]
fn rejects_release_record_with_wrong_parent_or_outside_main_first_parent_chain() -> Result<()> {
    let mut history = History::new()?;
    let root = history.root.path();
    let main = &history.env["GITHUB_SHA"];
    let revised = |parent: &str| json!({"version": "1.2.3", "repository": REPOSITORY, "branch": "main", "source": parent});
    fs::write(root.join(REVIEW), revised(&history.revision).to_string())?;
    let wrong = History::commit(root)?;
    history.event["workflow_run"]["head_sha"] = json!(wrong);
    let mut invalid_env = history.env.clone();
    invalid_env.insert("GITHUB_SHA", wrong);
    assert!(
        select(
            root,
            &|key| invalid_env.get(key).cloned().context("missing env"),
            &history.event,
            false
        )
        .is_err()
    );

    git(root, &["checkout", "-qb", "side", main])?;
    fs::write(root.join(REVIEW), revised(main).to_string())?;
    let side = History::commit(root)?;
    git(root, &["checkout", "-q", "main"])?;
    git(
        root,
        &[
            "merge",
            "-q",
            "--no-ff",
            "-s",
            "ours",
            "-m",
            "preserve main",
            "side",
        ],
    )?;
    history.env.insert(
        "GITHUB_SHA",
        String::from_utf8(git(root, &["rev-parse", "HEAD"])?)?
            .trim()
            .to_owned(),
    );
    history.event["workflow_run"]["head_sha"] = json!(side);
    assert!(
        history
            .select(false)
            .unwrap_err()
            .to_string()
            .contains("outside main history")
    );
    Ok(())
}
