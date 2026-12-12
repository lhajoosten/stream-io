//! Exercise the Windows guide with disposable profiles and scripted dialog choices.
use super::{approve, check_approval, denied_client, fixtures, port, profile};
use std::{fs, io::ErrorKind, net::TcpListener, path::Path};
use stream_io_native_session::{
    Change, LaptopPairing, ReviewError, Role, guided_review, laptop_pairing, review,
};

#[test]
#[ignore = "disposable loopback runner only"]
fn laptop_launch_and_refresh_are_local_and_read_only() {
    use LaptopPairing::*;
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let absent = fixtures().join("menu-offline");
    assert_eq!(laptop_pairing(&absent), Missing);
    assert!(!absent.exists());
    let dir = profile("menu-offline", "laptop", "host", port);
    let check = |expected| {
        let files =
            || ["pair.lock", "pair.policy", "pair.next"].map(|f| fs::read(dir.join(f)).ok());
        let before = files();
        assert_eq!(laptop_pairing(&dir), expected);
        assert_eq!(laptop_pairing(&dir), expected);
        assert!(files() == before);
        assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    };
    check(Missing);
    approve(&dir, Role::Laptop);
    check(Approved);
    // The local snapshot isn't a credential check or a grant.
    fs::remove_file(dir.join("identity-key.der")).unwrap();
    check(Approved);
    denied_client(&dir);
    assert_eq!(
        review(&dir, Role::Laptop, |_| true).unwrap(),
        Change::Revoked
    );
    check(Revoked);
    denied_client(&dir);
    fs::write(dir.join("pair.policy"), "damaged").unwrap();
    check(Unreadable);
    fs::remove_file(dir.join("pair.policy")).unwrap();
    check(Unreadable);
}

#[test]
#[ignore = "disposable loopback runner only"]
fn laptop_status_fails_closed_on_busy_or_interrupted_changes() {
    use LaptopPairing::*;
    let host = profile("menu-wrong-role", "host", "laptop", port());
    approve(&host, Role::Host);
    assert_eq!(laptop_pairing(&host), Unreadable);
    let dir = profile("menu-recovery", "laptop", "host", port());
    approve(&dir, Role::Laptop);
    let lock = dir.join("pair.lock");
    let guard = fs::File::options()
        .read(true)
        .write(true)
        .open(&lock)
        .unwrap();
    guard.lock().unwrap();
    assert_eq!(laptop_pairing(&dir), Unreadable);
    drop(guard);
    assert_eq!(laptop_pairing(&dir), Approved);
    let pending = dir.join("pair.next");
    fs::create_dir(&pending).unwrap();
    assert_eq!(laptop_pairing(&dir), Unreadable);
    assert!(review(&dir, Role::Laptop, |_| true).is_err());
    fs::remove_dir(pending).unwrap();
    // Active policy with a withdrawn permit must not enable Connect.
    assert_eq!(laptop_pairing(&dir), Unreadable);
    assert_eq!(
        review(&dir, Role::Laptop, |_| true).unwrap(),
        Change::Revoked
    );
    assert_eq!(laptop_pairing(&dir), Revoked);
    fs::remove_file(lock).unwrap();
    assert_eq!(laptop_pairing(&dir), Unreadable);
}

fn check_local(message: &str, role: Role) {
    assert!(message.starts_with(match role {
        Role::Host => "Gaming PC (host)",
        Role::Laptop => "Laptop (client)",
    }));
    assert!(message.contains("approval and availability are unchecked"));
    assert!(!message.contains("127.0.0.1"));
    assert!(!message.contains(".der"));
    // Public fingerprints belong only to the explicit approval confirmation.
    assert!(
        !message
            .split_whitespace()
            .any(|word| { word.len() >= 8 && word.bytes().all(|byte| byte.is_ascii_hexdigit()) })
    );
}

fn cancel(dir: &Path, role: Role, expected: &str, action: &str) {
    let records = || ["pair.lock", "pair.policy"].map(|file| fs::read(dir.join(file)).ok());
    let before = records();
    let result = guided_review(
        dir,
        role,
        |status| {
            check_local(status, role);
            assert!(status.contains(expected));
            assert!(status.contains(action));
            false
        },
        |_| panic!("unexpected confirmation"),
    );
    assert_eq!(result, Ok(Change::Declined));
    assert!(before == records());
    assert!(!dir.join("pair.next").exists());
}

#[test]
#[ignore = "disposable loopback runner only"]
fn local_progress_and_credential_free_revocation_on_each_device() {
    for (role, local, peer, next, replacement) in [
        (
            Role::Host,
            "host",
            "laptop",
            "stream-io-host.exe",
            "new laptop key",
        ),
        (
            Role::Laptop,
            "laptop",
            "host",
            "Connect to paired gaming PC",
            "new gaming PC key",
        ),
    ] {
        let dir = profile(&format!("guide-{local}"), local, peer, port());
        cancel(&dir, role, "No approval saved", "review approval");
        for accept in [false, true] {
            let result = guided_review(
                &dir,
                role,
                |_| true,
                |prompt| {
                    check_approval(&dir, prompt);
                    assert!(!dir.join("pair.lock").exists());
                    assert!(!dir.join("pair.policy").exists());
                    accept
                },
            )
            .unwrap();
            if !accept {
                assert_eq!(result, Change::Declined);
                assert!(result.guidance(role).is_none());
                continue;
            }
            assert_eq!(result, Change::Approved);
            let message = result.guidance(role).unwrap();
            check_local(&message, role);
            assert!(message.contains(next));
        }
        for file in [
            "root.der",
            "identity.der",
            "identity-key.der",
            "peer.der",
            "client-ip.txt",
            "host-address.txt",
        ] {
            fs::remove_file(dir.join(file)).unwrap();
        }
        cancel(&dir, role, "Approval saved here", "review revocation");
        let revoke = |accept| {
            guided_review(
                &dir,
                role,
                |_| true,
                |prompt| {
                    assert!(prompt.starts_with("Revoke"));
                    accept
                },
            )
        };
        assert_eq!(revoke(false), Ok(Change::Declined));
        let result = revoke(true).unwrap();
        assert_eq!(result, Change::Revoked);
        let message = result.guidance(role).unwrap();
        check_local(&message, role);
        assert!(message.contains(replacement));
        cancel(&dir, role, "Pairing revoked here", "review a new approval");
        // Fresh approval still requires fresh local credentials.
        assert_eq!(
            guided_review(&dir, role, |_| true, |_| panic!()),
            Err(ReviewError::Failed)
        );
    }
}

#[test]
#[ignore = "disposable loopback runner only"]
fn unreadable_or_incomplete_state_never_offers_a_change() {
    let host = profile("guide-unreadable", "host", "laptop", port());
    let unreadable = |role| {
        let error = guided_review(&host, role, |_| panic!(), |_| panic!()).unwrap_err();
        assert_eq!(error, ReviewError::Unreadable);
        let message = error.guidance(role);
        check_local(&message, role);
        assert!(message.contains("Cannot read local pairing status"));
    };
    approve(&host, Role::Host);
    unreadable(Role::Laptop);
    let path = host.join("pair.policy");
    fs::write(&path, "damaged").unwrap();
    unreadable(Role::Host);
    assert!(fs::read(&path).unwrap() == b"damaged");
    fs::remove_file(&path).unwrap();
    unreadable(Role::Host);
    assert!(!path.exists());
}

#[test]
#[ignore = "disposable loopback runner only"]
fn status_cannot_target_a_different_enrollment() {
    let dir = profile("guide-rotation", "host", "laptop", port());
    let role = Role::Host;
    let stale = |change: &dyn Fn()| {
        let result = guided_review(
            &dir,
            role,
            |_| {
                change();
                true
            },
            |_| panic!("stale status reached confirmation"),
        );
        assert_eq!(result, Err(ReviewError::Changed));
    };
    stale(&|| approve(&dir, role));
    let revoke = || assert_eq!(review(&dir, role, |_| true).unwrap(), Change::Revoked);
    // Rotate while the active status is visible. The active flag is unchanged.
    stale(&|| {
        revoke();
        fs::copy(
            fixtures().join("alternate-laptop.der"),
            dir.join("peer.der"),
        )
        .unwrap();
        let approved = guided_review(
            &dir,
            role,
            |status| {
                assert!(status.contains("Pairing revoked here"));
                true
            },
            |prompt| {
                check_approval(&dir, prompt);
                true
            },
        );
        assert_eq!(approved, Ok(Change::Approved));
    });
    stale(&revoke);
    cancel(&dir, role, "Pairing revoked here", "review a new approval");
    let result = guided_review(
        &dir,
        role,
        |_| {
            fs::write(dir.join("pair.policy"), "damaged").unwrap();
            true
        },
        |_| panic!(),
    );
    assert_eq!(result, Err(ReviewError::Unreadable));
}

#[test]
#[ignore = "disposable loopback runner only"]
fn credentials_revalidated_after_progress_and_confirmation() {
    let dir = profile("guide-credentials", "laptop", "host", port());
    let role = Role::Laptop;
    let peer = dir.join("peer.der");
    let result = guided_review(
        &dir,
        role,
        |_| {
            fs::remove_file(&peer).unwrap();
            true
        },
        |_| panic!(),
    );
    assert_eq!(result, Err(ReviewError::Failed));
    fs::copy(fixtures().join("host.der"), &peer).unwrap();
    let result = guided_review(
        &dir,
        role,
        |_| true,
        |prompt| {
            check_approval(&dir, prompt);
            fs::copy(fixtures().join("alternate-host.der"), &peer).unwrap();
            true
        },
    );
    assert_eq!(result, Err(ReviewError::Failed));
    cancel(&dir, role, "No approval saved", "review approval");
}

#[test]
#[ignore = "disposable loopback runner only"]
fn late_revocation_cannot_remove_a_replacement() {
    let dir = profile("guide-late", "laptop", "host", port());
    let role = Role::Laptop;
    approve(&dir, role);
    let result = guided_review(
        &dir,
        role,
        |_| true,
        |prompt| {
            assert!(prompt.starts_with("Revoke"));
            assert_eq!(review(&dir, role, |_| true).unwrap(), Change::Revoked);
            fs::copy(fixtures().join("alternate-host.der"), dir.join("peer.der")).unwrap();
            approve(&dir, role);
            true
        },
    );
    assert_eq!(result, Err(ReviewError::Failed));
    cancel(&dir, role, "Approval saved here", "review revocation");
}
