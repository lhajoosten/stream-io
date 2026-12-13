mod git;

use std::env;
use std::process::ExitCode;

const MAX_COMMITS: usize = 250;
const MAX_COMMIT_BYTES: usize = 1_048_576;
const SUBJECT_ERROR: &str = "Cannot safely read a commit message in the submitted range.";
const USAGE: &str = "Usage: stream-io-commit-title-check <base-revision> [head-revision]\n       stream-io-commit-title-check --title '<group>(scope): description'";

fn main() -> ExitCode {
    match check(env::args_os().skip(1)) {
        Ok(result) => {
            println!("{result}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn check(args: impl Iterator<Item = std::ffi::OsString>) -> Result<String, String> {
    let args = args
        .map(|arg| arg.into_string().map_err(|_| USAGE.to_owned()))
        .collect::<Result<Vec<_>, _>>()?;
    if let [option, title] = args.as_slice()
        && option == "--title"
    {
        return valid_title(title)
            .then(|| "Pull request title is valid.".into())
            .ok_or_else(|| {
                "Expected a pull request title in the form <group>(scope): description.".into()
            });
    }
    let (base, head) = match args.as_slice() {
        [option] if option == "--help" || option == "-h" => return Ok(USAGE.into()),
        [base] => (base.as_str(), "HEAD"),
        [base, head] => (base.as_str(), head.as_str()),
        _ => return Err(USAGE.into()),
    };
    let base = resolve_commit(base)?;
    let head = resolve_commit(head)?;
    let count = check_commit_titles(&base, &head)?;
    Ok(format!("{count} commit subject(s) are valid."))
}

fn resolve_commit(revision: &str) -> Result<String, String> {
    if revision.is_empty() || revision.starts_with('-') {
        return Err(USAGE.into());
    }
    let commit = format!("{revision}^{{commit}}");
    let result = git::output(&["rev-parse", "--verify", "--end-of-options", &commit])?;
    let sha = str::from_utf8(&result)
        .map_err(|_| SUBJECT_ERROR)?
        .trim_ascii_end();
    if !valid_sha(sha) {
        return Err(SUBJECT_ERROR.into());
    }
    Ok(sha.to_owned())
}

fn check_commit_titles(base: &str, head: &str) -> Result<usize, String> {
    let max_count = format!("--max-count={}", MAX_COMMITS + 1);
    let list = git::output(&["rev-list", &max_count, head, "--not", base, "--"])?;
    let commits: Vec<_> = str::from_utf8(&list)
        .map_err(|_| SUBJECT_ERROR)?
        .lines()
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

fn valid_sha(sha: &str) -> bool {
    matches!(sha.len(), 40 | 64)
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
