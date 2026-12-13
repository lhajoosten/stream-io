use serde_json::json;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{self, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const VALIDATOR: &str = env!("CARGO_BIN_EXE_stream-io-commit-title-check");
const WORKFLOW: &str = include_str!("../../../.github/workflows/conventional-titles.yml");
static NEXT_DIRECTORY: AtomicUsize = AtomicUsize::new(0);

struct Fixture {
    root: PathBuf,
    tree: String,
    base: String,
}

#[derive(Default)]
struct Case<'a> {
    target: Option<&'a str>,
    before: Option<&'a str>,
    checkout: Option<&'a str>,
    merge: Option<&'a str>,
    number_source: Option<&'a str>,
    ref_name: Option<&'a str>,
}

impl Fixture {
    fn new() -> Self {
        let sequence = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = env::temp_dir().join(format!(
            "stream-io-titles-{}-{timestamp}-{sequence}",
            process::id()
        ));
        fs::create_dir(&root).unwrap();
        let mut fixture = Self {
            root,
            tree: String::new(),
            base: String::new(),
        };
        fs::write(fixture.root.join("empty.gitconfig"), "").unwrap();
        fixture.git(&["init", "-q", "--object-format=sha1"], b"");
        fixture.tree = fixture.git(&["mktree"], b"");
        fixture.base = fixture.commit("base", &[]);
        fixture
    }

    fn command(&self, executable: impl AsRef<OsStr>) -> Command {
        let mut command = Command::new(executable);
        command.current_dir(&self.root);
        for (name, _) in env::vars_os() {
            let key = name.to_string_lossy();
            if key.starts_with("GIT_") || key.starts_with("GITHUB_") {
                command.env_remove(name);
            }
        }
        command.env("GIT_CONFIG_GLOBAL", self.root.join("empty.gitconfig"));
        command.env("GIT_CONFIG_NOSYSTEM", "1");
        command
    }

    fn git(&self, args: &[&str], input: &[u8]) -> String {
        let mut command = self.command("git");
        for role in ["AUTHOR", "COMMITTER"] {
            command.env(format!("GIT_{role}_NAME"), "Fixture");
            command.env(format!("GIT_{role}_EMAIL"), "fixture@example.invalid");
            command.env(format!("GIT_{role}_DATE"), "2025-01-01T00:00:00Z");
        }
        let mut child = command
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn commit(&self, title: &str, parents: &[&str]) -> String {
        let mut args = vec!["commit-tree", &self.tree];
        args.extend(parents.iter().flat_map(|parent| ["-p", *parent]));
        self.git(&args, format!("{title}\n").as_bytes())
    }

    fn raw_commit(&self, subject: &[u8], parent: &str) -> String {
        let identity = "Fixture <fixture@example.invalid> 1735689600 +0000";
        let mut message = format!(
            "tree {}\nparent {parent}\nauthor {identity}\ncommitter {identity}\n\n",
            self.tree
        )
        .into_bytes();
        message.extend_from_slice(subject);
        message.push(b'\n');
        self.git(&["hash-object", "-t", "commit", "-w", "--stdin"], &message)
    }

    fn check(&self, action: &str, head: &str, case: Case<'_>, expected: Result<usize, &str>) {
        let event_path = self.root.join("event.json");
        let event = json!({
            "action": action,
            "before": case.before,
            "pull_request": { "number": 42, "base": { "sha": self.base }, "head": { "sha": head } },
        })
        .to_string();
        let event = match case.number_source {
            Some(source) => event.replace("\"number\":42", &format!("\"number\":{source}")),
            None => event,
        };
        fs::write(&event_path, event).unwrap();
        let merge = case.merge.map(str::to_owned).unwrap_or_else(|| {
            self.commit("test merge", &[case.target.unwrap_or(&self.base), head])
        });
        self.git(
            &[
                "update-ref",
                "--no-deref",
                "HEAD",
                case.checkout.unwrap_or(&merge),
            ],
            b"",
        );
        let result = self
            .command(VALIDATOR)
            .env("GITHUB_EVENT_NAME", "pull_request")
            .env("GITHUB_EVENT_PATH", event_path)
            .env("GITHUB_REF", case.ref_name.unwrap_or("refs/pull/42/merge"))
            .env("GITHUB_SHA", merge)
            .output()
            .unwrap();
        let stdout = String::from_utf8(result.stdout).unwrap();
        let stderr = String::from_utf8(result.stderr).unwrap();
        match expected {
            Ok(count) => {
                assert!(result.status.success(), "{stderr}");
                assert_eq!(
                    stdout,
                    format!("{count} newly submitted commit subject(s) are valid.\n")
                );
            }
            Err(message) => {
                assert_eq!(result.status.code(), Some(1), "{stdout}");
                assert!(
                    stderr.contains(message),
                    "Expected {message:?} in {stderr:?}"
                );
            }
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn synchronize_excludes_integrated_history_and_the_previous_head() {
    let fixture = Fixture::new();
    let prior = fixture.commit("prior submission", &[&fixture.base]);
    let side = fixture.commit("feat: accepted", &[&fixture.base]);
    let target = fixture.commit("Merge pull request", &[&fixture.base, &side]);
    let head = fixture.commit("chore(ci): update", &[&target, &prior]);
    let case = || Case {
        before: Some(&prior),
        target: Some(&target),
        ..Case::default()
    };
    fixture.check("synchronize", &head, case(), Ok(1));
    let bad = fixture.commit("Merge submitted work", &[&target, &prior]);
    fixture.check("synchronize", &bad, case(), Err(&bad[..12]));
    fixture.check("synchronize", &prior, case(), Ok(0));
}

#[test]
fn open_and_reopen_check_all_submitted_history() {
    let fixture = Fixture::new();
    let first = fixture.commit("feat(core): first", &[&fixture.base]);
    let valid = fixture.commit("fix(core): second", &[&first]);
    let bad = fixture.commit("invalid", &[&first]);
    let merged = fixture.commit("chore(ci): merge", &[&valid, &bad]);
    for action in ["opened", "reopened"] {
        fixture.check(action, &valid, Case::default(), Ok(2));
        fixture.check(action, &merged, Case::default(), Err(&bad[..12]));
    }
}

#[test]
fn synchronize_requires_an_ancestral_full_previous_head_sha() {
    let fixture = Fixture::new();
    let head = fixture.commit("fix(core): rewritten", &[&fixture.base]);
    let other = fixture.commit("fix(core): old", &[&fixture.base]);
    let zero = "0".repeat(40);
    let newline = format!("{}\n", fixture.base);
    for before in [
        None,
        Some("HEAD"),
        Some(&zero),
        Some(&other),
        Some(&newline),
    ] {
        fixture.check(
            "synchronize",
            &head,
            Case {
                before,
                ..Case::default()
            },
            Err("fast-forward"),
        );
    }
}

#[test]
fn unverified_merge_or_base_fails_closed() {
    let fixture = Fixture::new();
    let head = fixture.commit("fix(core): submitted", &[&fixture.base]);
    let other = fixture.commit("fix(core): unrelated", &[&fixture.base]);
    let match_error = "Checkout does not match the pull request test merge.";
    let merge_error = "Cannot identify the pull request test merge.";
    let wrong = fixture.commit("wrong head", &[&fixture.base, &other]);
    let octopus = fixture.commit("extra parent", &[&fixture.base, &head, &other]);
    for merge in [&head, &wrong, &octopus] {
        fixture.check(
            "opened",
            &head,
            Case {
                merge: Some(merge),
                ..Case::default()
            },
            Err(match_error),
        );
    }
    let unrelated = fixture.commit("unrelated", &[]);
    fixture.check(
        "opened",
        &head,
        Case {
            target: Some(&unrelated),
            ..Case::default()
        },
        Err("recorded base"),
    );
    fixture.check(
        "opened",
        &head,
        Case {
            checkout: Some(&head),
            ..Case::default()
        },
        Err(match_error),
    );
    let newline = format!("{head}\n");
    fixture.check(
        "opened",
        &head,
        Case {
            merge: Some(&newline),
            checkout: Some(&head),
            ..Case::default()
        },
        Err(merge_error),
    );
    for number_source in ["0", "\"42\"", "42.0", "4.2e1", "9007199254740992"] {
        fixture.check(
            "opened",
            &head,
            Case {
                number_source: Some(number_source),
                ..Case::default()
            },
            Err(merge_error),
        );
    }
    fixture.check(
        "opened",
        &head,
        Case {
            ref_name: Some("refs/pull/43/merge"),
            ..Case::default()
        },
        Err(merge_error),
    );
}

#[test]
fn workflow_keeps_the_shared_title_check_and_calls_the_rust_validator() {
    assert!(WORKFLOW.contains("types: [opened, synchronize, reopened, edited, ready_for_review]"));
    assert!(WORKFLOW.contains(concat!(
        "  title:\n",
        "    permissions:\n",
        "      contents: read\n",
        "      pull-requests: read\n",
        "    uses: lhajoosten/rolling-release/.github/workflows/pr-title.yml@69a047b289a6f0ae42be24cfb97b1af6bd266b67\n",
    )));
    assert!(WORKFLOW.contains(
        "    if: github.event.action != 'edited' && github.event.action != 'ready_for_review'"
    ));
    assert!(WORKFLOW.contains("rustup toolchain install 1.100.1 --profile minimal"));
    assert!(WORKFLOW.contains(
        "cargo +1.100.1 fetch --locked --manifest-path tools/commit-title-check/Cargo.toml"
    ));
    assert!(WORKFLOW.contains(concat!(
        "      - name: Validate new commit subjects\n",
        "        run: cargo +1.100.1 run --frozen --quiet --manifest-path tools/commit-title-check/Cargo.toml\n",
    )));
}

#[test]
fn subjects_require_scope_and_preserve_strict_utf8_and_ecmascript_whitespace() {
    let fixture = Fixture::new();
    let first = fixture.commit("fix(core): example", &[&fixture.base]);
    let head = fixture.commit("fix(core)!: example", &[&first]);
    fixture.check("opened", &head, Case::default(), Ok(2));
    for subject in ["fix(core): \u{0085}", "fix(core): first line\nbody"] {
        let accepted = fixture.raw_commit(subject.as_bytes(), &fixture.base);
        fixture.check("opened", &accepted, Case::default(), Ok(1));
    }
    for subject in [
        "fix: example".as_bytes(),
        "fix(): example".as_bytes(),
        "fix( \u{00a0}\u{feff}): example".as_bytes(),
        "fix(core): example\r".as_bytes(),
        "fix(core): \u{feff}".as_bytes(),
        "\u{feff}fix(core): example".as_bytes(),
        b"fix(core): bad byte \xff",
    ] {
        let bad = fixture.raw_commit(subject, &head);
        let error = format!("Nonconventional commit subject(s): {}", &bad[..12]);
        fixture.check("opened", &bad, Case::default(), Err(&error));
    }
}

#[test]
fn commit_count_and_object_size_limits_are_enforced() {
    let fixture = Fixture::new();
    let mut head = fixture.base.clone();
    for _ in 0..250 {
        head = fixture.commit("fix(core): next", &[&head]);
    }
    fixture.check("opened", &head, Case::default(), Ok(250));
    let extra = fixture.commit("fix(core): extra", &[&head]);
    fixture.check("opened", &extra, Case::default(), Err("limited to 250"));

    let example = fixture.commit("fix(core): x", &[&fixture.base]);
    let size: usize = fixture
        .git(&["cat-file", "-s", &example], b"")
        .parse()
        .unwrap();
    let at_limit = 1_048_576 - size + 1;
    let allowed = fixture.commit(
        &format!("fix(core): {}", "x".repeat(at_limit)),
        &[&fixture.base],
    );
    fixture.check("opened", &allowed, Case::default(), Ok(1));
    let too_large = fixture.commit(
        &format!("fix(core): {}", "x".repeat(at_limit + 1)),
        &[&fixture.base],
    );
    fixture.check(
        "opened",
        &too_large,
        Case::default(),
        Err("Cannot safely read"),
    );
}
