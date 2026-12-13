mod git;

use serde_json::Value;
use std::env;
use std::fs;
use std::process::ExitCode;

const MAX_COMMITS: usize = 250;
const MAX_COMMIT_BYTES: usize = 1_048_576;
const MAX_SAFE_PR_NUMBER: u64 = 9_007_199_254_740_991;
const RANGE_ERROR: &str = "Cannot identify the exact pull request commit range.";
const MERGE_ERROR: &str = "Cannot identify the pull request test merge.";
const CHECKOUT_ERROR: &str = "Checkout does not match the pull request test merge.";
const BEFORE_ERROR: &str =
    "Cannot verify the previous pull request head. Use a fast-forward update.";
const SUBJECT_ERROR: &str = "Cannot safely read a commit message in the submitted range.";

fn main() -> ExitCode {
    match check_commit_titles() {
        Ok(count) => {
            println!("{count} newly submitted commit subject(s) are valid.");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn check_commit_titles() -> Result<usize, String> {
    let path = env::var_os("GITHUB_EVENT_PATH").ok_or(RANGE_ERROR)?;
    let bytes =
        fs::read(path).map_err(|error| format!("Cannot read pull request event: {error}"))?;
    let event: Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Cannot parse pull request event: {error}"))?;
    let action = event["action"].as_str().ok_or(RANGE_ERROR)?;
    let pull = &event["pull_request"];
    let base = revision(&pull["base"]["sha"]).ok_or(RANGE_ERROR)?;
    let head = revision(&pull["head"]["sha"]).ok_or(RANGE_ERROR)?;
    if !matches!(action, "opened" | "reopened" | "synchronize") {
        return Err(RANGE_ERROR.into());
    }

    // The event's base SHA can lag GitHub's test merge. Verify the exact
    // checkout, submitted head and ancestry of the recorded base.
    let number = pull["number"]
        .as_u64()
        .filter(|number| (1..=MAX_SAFE_PR_NUMBER).contains(number))
        .ok_or(MERGE_ERROR)?;
    let ref_name = format!("refs/pull/{number}/merge");
    let merge = env::var("GITHUB_SHA").map_err(|_| MERGE_ERROR)?;
    if env::var("GITHUB_EVENT_NAME").as_deref().ok() != Some("pull_request")
        || env::var("GITHUB_REF").as_deref().ok() != Some(ref_name.as_str())
        || !valid_sha(&merge)
    {
        return Err(MERGE_ERROR.into());
    }
    let checkout = git::output(&["rev-list", "--parents", "-1", "HEAD"])?;
    let parents: Vec<_> = str::from_utf8(&checkout)
        .map_err(|_| CHECKOUT_ERROR)?
        .split_ascii_whitespace()
        .collect();
    let [actual_merge, target, actual_head] = parents.as_slice() else {
        return Err(CHECKOUT_ERROR.into());
    };
    if *actual_merge != merge || *actual_head != head || !valid_sha(target) {
        return Err(CHECKOUT_ERROR.into());
    }
    if !git::is_ancestor(base, target)? {
        return Err("Cannot verify the test merge target against the recorded base.".into());
    }

    // Exclude the verified target and, on fast-forward updates, the previous
    // head. Submitted merges still need valid subjects.
    let max_count = format!("--max-count={}", MAX_COMMITS + 1);
    let mut args = vec!["rev-list", &max_count, head, "--not", target];
    if action == "synchronize" {
        let before = revision(&event["before"]).ok_or(BEFORE_ERROR)?;
        if !git::is_ancestor(before, head)? {
            return Err(BEFORE_ERROR.into());
        }
        args.push(before);
    }
    let list = git::output(&args)?;
    let commits: Vec<_> = str::from_utf8(&list)
        .map_err(|_| SUBJECT_ERROR)?
        .trim_end_matches(js_whitespace)
        .split_terminator('\n')
        .collect();
    if commits.len() > MAX_COMMITS {
        return Err("Commit title check is limited to 250 commits; split the pull request.".into());
    }

    let mut invalid = Vec::new();
    for sha in &commits {
        if !valid_sha(sha) {
            return Err(SUBJECT_ERROR.into());
        }
        let size = git::output(&["cat-file", "-s", sha])?;
        let size = str::from_utf8(&size)
            .ok()
            .and_then(|size| size.trim().parse::<usize>().ok())
            .filter(|size| (1..=MAX_COMMIT_BYTES).contains(size));
        if size.is_none() {
            return Err(SUBJECT_ERROR.into());
        }

        let message = git::output(&["show", "-s", "--format=%B", sha])?;
        let subject = message
            .split(|&byte| byte == b'\n')
            .next()
            .unwrap_or_default();
        // Decode only the first line. UTF-8 validation leaves a leading BOM
        // intact so it is still checked against the title grammar.
        if !str::from_utf8(subject).is_ok_and(valid_title) {
            invalid.push(&sha[..12]);
        }
    }
    if !invalid.is_empty() {
        return Err(format!(
            "Nonconventional commit subject(s): {}",
            invalid.join(", ")
        ));
    }
    Ok(commits.len())
}

fn revision(value: &Value) -> Option<&str> {
    value.as_str().filter(|sha| valid_sha(sha))
}

fn valid_sha(sha: &str) -> bool {
    sha.len() == 40
        && sha
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

fn valid_title(title: &str) -> bool {
    let Some((group, scoped)) = title.split_once('(') else {
        return false;
    };
    if !matches!(
        group,
        "feat"
            | "fix"
            | "perf"
            | "revert"
            | "docs"
            | "build"
            | "chore"
            | "ci"
            | "refactor"
            | "style"
            | "test"
    ) {
        return false;
    }
    let Some((scope, rest)) = scoped.split_once(')') else {
        return false;
    };
    if scope.contains(['(', '\r', '\n']) || scope.trim_matches(js_whitespace).is_empty() {
        return false;
    }

    rest.strip_prefix('!')
        .unwrap_or(rest)
        .strip_prefix(": ")
        .is_some_and(|description| {
            !description.contains(['\r', '\n'])
                && !description.trim_matches(js_whitespace).is_empty()
        })
}

fn js_whitespace(character: char) -> bool {
    matches!(
        character,
        '\t'..='\r'
            | ' '
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
            | '\u{FEFF}'
    )
}
