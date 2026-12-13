use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{self, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const VALIDATOR: &str = env!("CARGO_BIN_EXE_stream-io-commit-title-check");
static NEXT_DIRECTORY: AtomicUsize = AtomicUsize::new(0);

struct Fixture {
    root: PathBuf,
    tree: String,
    base: String,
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
            if key.starts_with("GIT_") {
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

    fn check(&self, args: &[&str], expected: Result<&str, &str>) {
        let result = self.command(VALIDATOR).args(args).output().unwrap();
        let stdout = String::from_utf8(result.stdout).unwrap();
        let stderr = String::from_utf8(result.stderr).unwrap();
        match expected {
            Ok(message) => {
                assert!(result.status.success(), "{stderr}");
                assert_eq!(stdout.trim_end(), message);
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
fn checks_all_submitted_history_and_excludes_integrated_commits() {
    let fixture = Fixture::new();
    let integrated = fixture.commit("Merge accepted work", &[&fixture.base]);
    let new = fixture.commit("fix(core): update", &[&fixture.base]);
    let head = fixture.commit("chore(ci): merge", &[&new, &integrated]);
    fixture.git(&["update-ref", "refs/heads/target", &integrated], b"");
    fixture.git(&["update-ref", "--no-deref", "HEAD", &head], b"");
    fixture.check(&["target"], Ok("2 commit subject(s) are valid."));
    fixture.check(&["target", &new], Ok("1 commit subject(s) are valid."));
    fixture.check(&["target", "HEAD^2"], Ok("0 commit subject(s) are valid."));
    fixture.check(&[&fixture.base, &head], Err(&integrated[..12]));
}

#[test]
fn rejects_invalid_range_arguments_and_objects() {
    let fixture = Fixture::new();
    fixture.check(&[], Err("Usage:"));
    fixture.check(&["--all"], Err("Usage:"));
    fixture.check(&["missing", &fixture.base], Err("rev-parse"));
    fixture.check(&[&fixture.tree, &fixture.base], Err("rev-parse"));
    fixture.check(&[&fixture.base, "--all"], Err("Usage:"));
}

#[test]
fn validates_a_standalone_title() {
    let fixture = Fixture::new();
    fixture.check(
        &["--title", "fix(core)!: example"],
        Ok("Pull request title is valid."),
    );
    for title in [
        "fix: example",
        "fix(): example",
        "fix(core): \u{feff}",
        "fix(core): first\nsecond",
    ] {
        fixture.check(&["--title", title], Err("Expected a pull request title"));
    }
}

#[test]
fn subjects_require_scope_and_preserve_strict_utf8_and_ecmascript_whitespace() {
    let fixture = Fixture::new();
    let first = fixture.commit("fix(core): example", &[&fixture.base]);
    let head = fixture.commit("fix(core)!: example", &[&first]);
    fixture.check(
        &[&fixture.base, &head],
        Ok("2 commit subject(s) are valid."),
    );
    for subject in ["fix(core): \u{0085}", "fix(core): first line\nbody"] {
        let accepted = fixture.raw_commit(subject.as_bytes(), &fixture.base);
        fixture.check(
            &[&fixture.base, &accepted],
            Ok("1 commit subject(s) are valid."),
        );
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
        fixture.check(&[&fixture.base, &bad], Err(&bad[..12]));
    }
}

#[test]
fn commit_count_and_object_size_limits_are_enforced() {
    let fixture = Fixture::new();
    let mut head = fixture.base.clone();
    for _ in 0..250 {
        head = fixture.commit("fix(core): next", &[&head]);
    }
    fixture.check(
        &[&fixture.base, &head],
        Ok("250 commit subject(s) are valid."),
    );
    let extra = fixture.commit("fix(core): extra", &[&head]);
    fixture.check(&[&fixture.base, &extra], Err("limited to 250"));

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
    fixture.check(
        &[&fixture.base, &allowed],
        Ok("1 commit subject(s) are valid."),
    );
    let too_large = fixture.commit(
        &format!("fix(core): {}", "x".repeat(at_limit + 1)),
        &[&fixture.base],
    );
    fixture.check(&[&fixture.base, &too_large], Err("Cannot safely read"));
}
