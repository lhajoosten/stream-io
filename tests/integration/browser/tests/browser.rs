use std::path::Path;
use std::process::Command;
use std::{fs, io};

const NPM: &str = if cfg!(windows) { "npm.cmd" } else { "npm" };

fn command(directory: &Path, program: &str, args: &[&str]) -> Command {
    let mut command = Command::new(program);
    command
        .current_dir(directory)
        .args(args)
        .env_remove("DEBUG")
        .env_remove("PWDEBUG")
        .env("PLAYWRIGHT_NO_COPY_PROMPT", "1");
    command
}

fn run(directory: &Path, program: &str, args: &[&str]) {
    let status = command(directory, program, args)
        .status()
        .unwrap_or_else(|error| panic!("Could not start {program} {args:?}: {error}"));
    assert!(status.success(), "{program} {args:?} failed with {status}");
}

fn read_output(directory: &Path, program: &str, args: &[&str]) -> String {
    let output = command(directory, program, args)
        .output()
        .unwrap_or_else(|error| panic!("Could not start {program} {args:?}: {error}"));
    assert!(
        output.status.success(),
        "{program} {args:?} failed with {}",
        output.status
    );
    String::from_utf8(output.stdout).expect("tool version is UTF-8")
}

#[test]
#[ignore = "requires pinned Node/npm dependencies, Playwright Chromium and disposable loopback ports"]
fn browser_and_smtp() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let laptop = root.join("apps/laptop");
    let account = root.join("prototypes/account-service");
    let node_version =
        fs::read_to_string(laptop.join(".nvmrc")).expect("read the Node version pin");
    assert_eq!(
        read_output(&laptop, "node", &["--version"]).trim(),
        format!("v{}", node_version.trim())
    );
    let npm_version = read_output(
        &laptop,
        "node",
        &["-p", "require('./package.json').engines.npm"],
    );
    assert_eq!(
        read_output(&laptop, NPM, &["--version"]).trim(),
        npm_version.trim()
    );

    let account_page = laptop.join("dist-accounts/index.html");
    let account_before = optional_file(&account_page);
    let account_dist_existed = laptop.join("dist-accounts").try_exists().unwrap();
    for script in ["lint", "fmt:check", "test:unit", "build"] {
        run(&laptop, NPM, &["run", script]);
    }
    for page in ["dist-native/index.html", "dist-setup/index.html"] {
        assert!(
            laptop.join(page).is_file(),
            "The laptop build did not produce {page}"
        );
    }
    assert!(
        !laptop.join("dist").try_exists().unwrap(),
        "Unexpected default Vite output"
    );
    assert_eq!(
        laptop.join("dist-accounts").try_exists().unwrap(),
        account_dist_existed
    );
    assert_eq!(
        optional_file(&account_page),
        account_before,
        "The laptop build changed the account page"
    );
    run(&laptop, NPM, &["run", "test:setup"]);
    run(&account, NPM, &["test"]);
    run(&laptop, NPM, &["run", "build:accounts"]);
    run(&laptop, NPM, &["run", "test:accounts"]);
    run(&laptop, "node", &["account-tests/journey.ts"]);
}

fn optional_file(path: &Path) -> Option<Vec<u8>> {
    match fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => panic!("Could not inspect build output {}: {error}", path.display()),
    }
}
