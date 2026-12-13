use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::Value;
use unicode_casefold::UnicodeCaseFold;

use crate::preview::{Preview, asset_slices, verify};
use crate::{REPOSITORY, digest, git};

pub type Api<'a> = dyn FnMut(&str, Option<&[u8]>) -> Result<Value> + 'a;

pub fn valid_tag(tag: &str) -> bool {
    let Some(version) = tag.strip_prefix('v') else {
        return false;
    };
    let components: Vec<_> = version.split('.').collect();
    components.len() == 3
        && components.iter().all(|number| {
            *number == "0"
                || (!number.is_empty()
                    && !number.starts_with('0')
                    && number.bytes().all(|byte| byte.is_ascii_digit()))
        })
}

pub fn validate_dispatch(
    value: impl Fn(&str) -> Result<String>,
    publishing: bool,
) -> Result<(String, String)> {
    ensure!(
        value("GITHUB_EVENT_NAME")? == "workflow_dispatch"
            && value("GITHUB_REPOSITORY")? == REPOSITORY
            && value("DEFAULT_BRANCH")? == "main"
            && value("GITHUB_REF")? == "refs/heads/main"
            && value("GITHUB_REF_PROTECTED")? == "true",
        "Dispatch only from protected default main",
    );
    let publish = value("PUBLISH")?;
    ensure!(
        matches!(publish.as_str(), "yes" | "no"),
        "Invalid publication choice"
    );
    if publishing || publish == "yes" {
        ensure!(
            publish == "yes" && value("OPT_IN")? == "true",
            "Publication requires explicit dispatch and repository opt-in",
        );
    }
    let tag = value("TAG")?;
    let sha = value("SOURCE_SHA")?;
    ensure!(valid_tag(&tag), "Expected vX.Y.Z");
    ensure!(
        sha.len() == 40
            && sha
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')),
        "Expected full lowercase commit SHA"
    );
    Ok((tag, sha))
}

pub fn check_landing(root: &Path, tag: &str, sha: &str, main: &str) -> Result<()> {
    #[derive(Deserialize)]
    struct Review {
        repository: String,
        branch: String,
        source: String,
        version: String,
    }

    let head = git(root, &["rev-parse", "HEAD"])?;
    ensure!(
        std::str::from_utf8(&head)?.trim() == main,
        "Wrong tools checkout"
    );
    let history = git(root, &["rev-list", "--first-parent", main])?;
    ensure!(
        std::str::from_utf8(&history)?
            .lines()
            .any(|entry| entry == sha),
        "Release is outside main history"
    );
    let record: Review = serde_json::from_slice(&git(
        root,
        &["show", &format!("{sha}:.rolling-release/review.json")],
    )?)?;
    let parent = git(root, &["rev-parse", &format!("{sha}^")])?;
    ensure!(
        record.repository == REPOSITORY
            && record.branch == "main"
            && record.source == std::str::from_utf8(&parent)?.trim()
            && format!("v{}", record.version) == tag,
        "Expected the reviewed Rolling Release landing",
    );
    Ok(())
}

pub fn release_id(
    api: &mut Api<'_>,
    tag: &str,
    sha: &str,
    uploading: bool,
    authors: Option<&[&str]>,
) -> Result<u64> {
    let release = api(&format!("releases/tags/{tag}"), None)?;
    ensure!(
        release["tag_name"] == tag
            && release["name"] == tag
            && release["target_commitish"] == sha
            && release["draft"] == false
            && release["prerelease"] == false,
        "Expected an existing published Rolling Release for this revision",
    );
    if let Some(authors) = authors {
        let author = release["author"]["login"]
            .as_str()
            .context("Missing release author")?;
        ensure!(authors.contains(&author), "Unexpected release author");
    }
    if uploading {
        ensure!(
            release["immutable"] == false,
            "Release must allow asset uploads"
        );
    }
    let id = release["id"]
        .as_u64()
        .filter(|id| *id > 0)
        .context("Invalid release ID")?;
    let reference = api(&format!("git/ref/tags/{tag}"), None)?;
    ensure!(
        reference["ref"] == format!("refs/tags/{tag}")
            && reference["object"]["type"] == "commit"
            && reference["object"]["sha"] == sha,
        "Release tag is missing or moved",
    );
    Ok(id)
}

fn check_asset(asset: &Value, name: &str, data: &[u8]) -> Result<()> {
    ensure!(
        asset["name"] == name
            && asset["state"] == "uploaded"
            && asset["size"].as_u64() == Some(data.len() as u64)
            && asset["digest"] == format!("sha256:{}", digest(data)),
        "Missing digest, incomplete or conflicting asset: {name}",
    );
    Ok(())
}

fn existing<'a>(
    api: &mut Api<'_>,
    release: u64,
    assets: &[(&'a str, &'a [u8])],
) -> Result<BTreeSet<&'a str>> {
    let wanted: BTreeMap<String, _> = assets
        .iter()
        .map(|&(name, data)| (name.case_fold().collect(), (name, data)))
        .collect();
    let mut matches = BTreeSet::new();
    for page in 1..=10 {
        let response = api(
            &format!("releases/{release}/assets?per_page=100&page={page}"),
            None,
        )?;
        let items = response.as_array().context("Invalid release asset list")?;
        for item in items {
            let item_name = item["name"]
                .as_str()
                .context("Missing release asset name")?;
            let folded: String = item_name.case_fold().collect();
            if let Some(&(name, data)) = wanted.get(&folded) {
                ensure!(matches.insert(name), "Duplicate release asset: {name}");
                check_asset(item, name, data)?;
            }
        }
        if items.len() < 100 {
            return Ok(matches);
        }
    }
    bail!("Too many release assets to verify safely");
}

pub fn append_assets<'a>(
    api: &mut Api<'_>,
    tag: &str,
    sha: &str,
    expected_id: u64,
    assets: impl IntoIterator<Item = (&'a str, &'a [u8])>,
    authors: Option<&[&str]>,
) -> Result<()> {
    let assets: Vec<_> = assets.into_iter().collect();
    for (name, _) in &assets {
        ensure!(
            !name.is_empty()
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_')),
            "Invalid release asset name: {name}",
        );
    }
    let recheck = |api: &mut Api<'_>| -> Result<()> {
        ensure!(
            release_id(api, tag, sha, true, authors)? == expected_id,
            "Release replaced during build"
        );
        Ok(())
    };

    recheck(api)?;
    let present = existing(api, expected_id, &assets)?;
    for &(name, data) in &assets {
        if present.contains(name) {
            println!("Already present and identical: {name}");
            continue;
        }
        recheck(api)?;
        let uploaded = api(
            &format!("releases/{expected_id}/assets?name={name}"),
            Some(data),
        )?;
        check_asset(&uploaded, name, data)?;
        println!("Verified {}  {name}", digest(data));
    }
    let wanted = assets.iter().map(|&(name, _)| name).collect();
    ensure!(
        existing(api, expected_id, &assets)? == wanted,
        "Incomplete upload"
    );
    recheck(api)
}

pub fn publish(
    api: &mut Api<'_>,
    preview: &Preview,
    expected_id: u64,
    checksum: &str,
    folder: &Path,
) -> Result<()> {
    let assets = verify(preview, folder, checksum)?;
    append_assets(
        api,
        &preview.tag,
        &preview.revision,
        expected_id,
        asset_slices(&assets),
        None,
    )
}

#[cfg(not(windows))]
pub fn github(token: String) -> impl FnMut(&str, Option<&[u8]>) -> Result<Value> {
    use std::time::Duration;

    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(60)))
        .build()
        .new_agent();
    move |path, data| {
        const ACCEPT: &str = "application/vnd.github+json";
        const VERSION: &str = "2022-11-28";
        let authorization = format!("Bearer {token}");
        let mut response = if let Some(data) = data {
            let media_type = if path.ends_with(".zip") {
                "application/zip"
            } else if path.ends_with(".exe") {
                "application/octet-stream"
            } else {
                "text/plain"
            };
            agent
                .post(format!(
                    "https://uploads.github.com/repos/{REPOSITORY}/{path}"
                ))
                .header("Accept", ACCEPT)
                .header("Authorization", &authorization)
                .header("X-GitHub-Api-Version", VERSION)
                .header("Content-Type", media_type)
                .send(data)?
        } else {
            agent
                .get(format!("https://api.github.com/repos/{REPOSITORY}/{path}"))
                .header("Accept", ACCEPT)
                .header("Authorization", &authorization)
                .header("X-GitHub-Api-Version", VERSION)
                .call()?
        };
        ensure!(
            response.status().is_success(),
            "GitHub API status {}",
            response.status()
        );
        Ok(response
            .body_mut()
            .with_config()
            .limit(2 * 1024 * 1024)
            .read_json()?)
    }
}
