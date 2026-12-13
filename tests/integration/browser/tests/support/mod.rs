use std::fs;
use std::path::Path;
use std::process::Command;

pub const PNPM: &str = "pnpm";

pub fn command(directory: &Path, program: &str, args: &[&str]) -> Command {
    let mut command = if cfg!(windows) && program == PNPM {
        let mut shell = Command::new("cmd.exe");
        shell.args(["/d", "/c", PNPM]);
        shell
    } else {
        Command::new(program)
    };
    command
        .current_dir(directory)
        .args(args)
        .env_remove("DEBUG")
        .env_remove("PWDEBUG")
        .env("PLAYWRIGHT_NO_COPY_PROMPT", "1");
    command
}

pub fn run(directory: &Path, program: &str, args: &[&str]) {
    let status = command(directory, program, args)
        .status()
        .unwrap_or_else(|error| panic!("Could not start {program} {args:?}: {error}"));
    assert!(status.success(), "{program} {args:?} failed with {status}");
}

pub fn read_output(directory: &Path, program: &str, args: &[&str]) -> String {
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

pub fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.."))
}

pub fn check_toolchain() {
    static CHECKED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    CHECKED.get_or_init(|| {
        let laptop = root().join("apps/laptop");
        let node_version =
            fs::read_to_string(laptop.join(".nvmrc")).expect("read the Node version pin");
        assert_eq!(
            read_output(&laptop, "node", &["--version"]).trim(),
            format!("v{}", node_version.trim())
        );
        let pnpm_version = read_output(
            &laptop,
            "node",
            &["-p", "require('./package.json').engines.pnpm"],
        );
        assert_eq!(
            read_output(&laptop, PNPM, &["--version"]).trim(),
            pnpm_version.trim()
        );
    });
}
