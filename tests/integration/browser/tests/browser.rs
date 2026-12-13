mod support;

use std::path::Path;
use std::{fs, io};
use support::{PNPM, check_toolchain, root, run};

#[test]
#[ignore = "requires pinned Node/pnpm dependencies, Playwright Chromium and disposable loopback ports"]
fn browser_and_smtp() {
    check_toolchain();
    let laptop = root().join("apps/laptop");
    let account_page = laptop.join("dist-accounts/index.html");
    let account_before = optional_file(&account_page);
    let account_dist_existed = laptop.join("dist-accounts").try_exists().unwrap();
    for script in ["lint", "fmt:check", "test:unit", "build"] {
        run(&laptop, PNPM, &["run", script]);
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
    run(&laptop, PNPM, &["run", "test:setup"]);
    run(&laptop, PNPM, &["run", "build:accounts"]);
    run(&laptop, PNPM, &["run", "test:accounts"]);
    run(&laptop, "node", &["account-tests/journey.ts"]);
}

fn optional_file(path: &Path) -> Option<Vec<u8>> {
    match fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => panic!("Could not inspect build output {}: {error}", path.display()),
    }
}
