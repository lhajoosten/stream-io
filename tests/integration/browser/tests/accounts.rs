mod support;

#[path = "support/accounts.rs"]
mod account_support;

use std::net::TcpStream;
use std::process::Stdio;
use std::sync::Barrier;
use std::thread;
use std::time::Duration;

use account_support::{EMAIL, Fixture, NAME, directory, field, password, verified, wait_for_exit};
use serde_json::json;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[test]
#[ignore = "requires pinned Node/pnpm dependencies and disposable loopback ports"]
fn registration_resend_profile_and_sign_out() {
    let mut fixture = Fixture::spawn(None);
    let mut client = fixture.start();
    let password = password();
    assert!(client.session().is_null());
    client.error(
        "/sign-up/email",
        json!({"email": EMAIL, "password": password, "name": " "}),
        400,
        "INVALID_INPUT",
    );
    client.error(
        "/sign-up/email",
        json!({"email": EMAIL, "password": "short", "name": NAME}),
        400,
        "INVALID_INPUT",
    );
    let signup = client.signup(&password);
    assert!(signup == json!({"status": true}));
    fixture.mail_token(&client, "verify");
    assert!(
        client.post(
            "/sign-up/email",
            json!({"email": EMAIL, "password": password, "name": "Other"}),
        ) == signup
    );
    client.error(
        "/sign-in/email",
        json!({"email": EMAIL, "password": password}),
        403,
        "EMAIL_NOT_VERIFIED",
    );
    client.error(
        "/verify-email",
        json!({"token": "invalid"}),
        401,
        "INVALID_TOKEN",
    );
    client.post("/send-verification-email", json!({"email": EMAIL}));
    let token = fixture.mail_token(&client, "verify");
    client.post("/verify-email", json!({"token": token}));
    assert!(client.session().is_null());

    let first = client.login(&password);
    let user_id = field(&first["user"], "id");
    assert!(
        first["user"]
            == json!({
                "id": user_id, "name": NAME, "email": EMAIL, "emailVerified": true, "twoFactorEnabled": false,
            })
    );
    assert_eq!(first.as_object().unwrap().len(), 2);
    let expiry = OffsetDateTime::parse(field(&first, "expiresAt"), &Rfc3339)
        .expect("ISO timestamp for session expiration");
    assert!(expiry > OffsetDateTime::now_utc());

    client.error(
        "/update-user",
        json!({"userId": "stale", "name": "Other"}),
        401,
        "UNAUTHORIZED",
    );
    client.error(
        "/update-user",
        json!({"userId": user_id, "name": "Other", "email": EMAIL}),
        400,
        "INVALID_INPUT",
    );
    assert!(client.session() == first);
    client.post(
        "/update-user",
        json!({"userId": user_id, "name": " New name "}),
    );
    assert_eq!(client.session()["user"]["name"], "New name");
    let mut signed_in = client.clone();
    client.post("/sign-out", json!({"userId": user_id}));
    assert!(client.session().is_null());
    assert!(signed_in.session().is_null());
}

#[test]
#[ignore = "requires pinned Node/pnpm dependencies and disposable loopback ports"]
fn authenticator_enrollment_recovery_replacement_and_disable() {
    let mut fixture = Fixture::spawn(None);
    let mut client = fixture.start();
    let mut another = client.clone();
    let secret = password();
    verified(&mut fixture, &mut client, &secret);
    let signed_in = client.login(&secret);
    let user_id = field(&signed_in["user"], "id");
    another.login(&secret);
    let identity = json!({"userId": user_id, "password": secret});
    let wrong = json!({"userId": user_id, "password": password()});

    client.error("/two-factor/enable", wrong.clone(), 400, "INVALID_PASSWORD");
    client.post("/two-factor/enable", identity.clone());
    assert_eq!(client.session()["user"]["twoFactorEnabled"], false);
    let setup = client.post("/two-factor/enable", identity.clone());
    assert_eq!(setup["backupCodes"].as_array().unwrap().len(), 10);
    let first = fixture.totp(&setup["totpURI"], 0);
    another.error(
        "/two-factor/verify-totp",
        json!({"userId": user_id, "code": first}),
        401,
        "ENROLLMENT_EXPIRED",
    );
    let stale = fixture.totp(&setup["totpURI"], -8);
    client.error(
        "/two-factor/verify-totp",
        json!({"userId": user_id, "code": stale}),
        401,
        "INVALID_CODE",
    );
    assert_eq!(
        client.post(
            "/two-factor/verify-totp",
            json!({"userId": user_id, "code": first})
        )["user"]["twoFactorEnabled"],
        true
    );
    assert!(another.session().is_null());
    client.post("/sign-out", json!({"userId": user_id}));
    assert!(client.login(&secret) == json!({"twoFactorRedirect": true}));
    assert!(client.session().is_null());
    client.error(
        "/two-factor/verify-totp",
        json!({"code": first}),
        401,
        "INVALID_TWO_FACTOR_COOKIE",
    );
    assert!(client.session().is_null());
    client.login(&secret);
    let next = fixture.totp(&setup["totpURI"], 1);
    assert_eq!(
        client.post("/two-factor/verify-totp", json!({"code": next}))["user"]["id"],
        user_id
    );

    client.error(
        "/two-factor/generate-backup-codes",
        wrong.clone(),
        400,
        "INVALID_PASSWORD",
    );
    client.post("/sign-out", json!({"userId": user_id}));
    client.login(&secret);
    client.post(
        "/two-factor/verify-backup-code",
        json!({"code": setup["backupCodes"][0]}),
    );
    client.post("/sign-out", json!({"userId": user_id}));
    client.login(&secret);
    client.error(
        "/two-factor/verify-backup-code",
        json!({"code": setup["backupCodes"][0]}),
        401,
        "INVALID_BACKUP_CODE",
    );
    client.post(
        "/two-factor/verify-backup-code",
        json!({"code": setup["backupCodes"][1]}),
    );
    let replacement = client.post("/two-factor/generate-backup-codes", identity.clone());
    client.error("/two-factor/disable", wrong, 400, "INVALID_PASSWORD");
    client.post("/sign-out", json!({"userId": user_id}));
    client.login(&secret);
    client.error(
        "/two-factor/verify-backup-code",
        json!({"code": setup["backupCodes"][2]}),
        401,
        "INVALID_BACKUP_CODE",
    );
    client.post(
        "/two-factor/verify-backup-code",
        json!({"code": replacement["backupCodes"][0]}),
    );
    client.post("/two-factor/disable", identity);
    assert_eq!(client.session()["user"]["twoFactorEnabled"], false);
    client.post("/sign-out", json!({"userId": user_id}));
    assert_eq!(client.login(&secret)["user"]["twoFactorEnabled"], false);
}

#[test]
#[ignore = "requires pinned Node/pnpm dependencies and disposable loopback ports"]
fn reset_revokes_sessions_challenges_and_links_and_preserves_second_factor() {
    let mut fixture = Fixture::spawn(None);
    let mut client = fixture.start();
    let mut pending = client.clone();
    let original_password = password();
    verified(&mut fixture, &mut client, &original_password);
    let signed_in = client.login(&original_password);
    let user_id = field(&signed_in["user"], "id");
    let setup = client.post(
        "/two-factor/enable",
        json!({"userId": user_id, "password": original_password}),
    );
    let code = fixture.totp(&setup["totpURI"], 0);
    client.post(
        "/two-factor/verify-totp",
        json!({"userId": user_id, "code": code}),
    );
    pending.login(&original_password);

    let new_password = password();
    let unknown = client.post(
        "/request-password-reset",
        json!({"email": "unknown@example.invalid"}),
    );
    assert!(client.post("/request-password-reset", json!({"email": EMAIL})) == unknown);
    let old = fixture.mail_token(&client, "reset");
    client.post("/request-password-reset", json!({"email": EMAIL}));
    let token = fixture.mail_token(&client, "reset");
    let reset = json!({"token": token, "newPassword": new_password});
    client.post("/reset-password", reset.clone());
    client.error("/reset-password", reset, 400, "INVALID_TOKEN");
    client.error(
        "/reset-password",
        json!({"token": old, "newPassword": new_password}),
        400,
        "INVALID_TOKEN",
    );
    assert!(client.session().is_null());
    pending.error(
        "/two-factor/verify-backup-code",
        json!({"code": setup["backupCodes"][0]}),
        401,
        "INVALID_TWO_FACTOR_COOKIE",
    );
    client.error(
        "/sign-in/email",
        json!({"email": EMAIL, "password": original_password}),
        401,
        "INVALID_EMAIL_OR_PASSWORD",
    );
    assert!(client.login(&new_password) == json!({"twoFactorRedirect": true}));
    assert!(client.session().is_null());
    client.post(
        "/two-factor/verify-backup-code",
        json!({"code": setup["backupCodes"][0]}),
    );
    assert_eq!(client.session()["user"]["twoFactorEnabled"], true);
}

#[test]
#[ignore = "requires pinned Node/pnpm dependencies and disposable loopback ports"]
fn restart_persists_verified_accounts_and_closes_both_listeners() {
    let directory = tempfile::tempdir().expect("create disposable database directory");
    let database = directory.path().join("accounts.sqlite");
    let mut fixture = Fixture::spawn(Some(&database));
    let mut original = fixture.start();
    let password = password();
    verified(&mut fixture, &mut original, &password);

    fixture.stop();
    for address in [original.http_address, original.smtp_address] {
        assert!(
            TcpStream::connect_timeout(&address.into(), Duration::from_secs(2)).is_err(),
            "old fixture listener is still reachable at {address}"
        );
    }
    assert!(database.is_file());
    let mut reopened = fixture.start();
    assert_eq!(reopened.login(&password)["user"]["name"], NAME);
    fixture.stop();
}

#[test]
#[ignore = "requires pinned Node/pnpm dependencies and disposable loopback ports"]
fn static_entry_same_origin_explicit_api_and_bounded_mail() {
    let mut fixture = Fixture::spawn(None);
    let mut client = fixture.start();
    let entry = client.entry();
    assert_eq!(entry.status().as_u16(), 200);
    assert!(
        entry.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("connect-src 'self'")
    );
    assert_eq!(entry.headers()["referrer-policy"], "no-referrer");
    let mut foreign = client.clone();
    foreign.request_origin = "https://other.invalid".into();
    foreign.error("/sign-up/email", json!({}), 403, "FORBIDDEN");
    client.error("/two-factor/get-totp-uri", json!({}), 404, "NOT_FOUND");
    client.error(
        "/sign-in/email",
        json!({"email": EMAIL, "password": password(), "rememberMe": true}),
        400,
        "INVALID_INPUT",
    );
    for _ in 0..12 {
        client.post("/request-password-reset", json!({"email": EMAIL}));
    }
    client.error(
        "/request-password-reset",
        json!({"email": EMAIL}),
        429,
        "TOO_MANY_REQUESTS",
    );
}

#[test]
#[ignore = "requires pinned Node/pnpm dependencies and disposable loopback ports"]
fn concurrent_redemption_of_one_reset_link_succeeds_once() {
    let mut fixture = Fixture::spawn(None);
    let mut client = fixture.start();
    verified(&mut fixture, &mut client, &password());
    client.post("/request-password-reset", json!({"email": EMAIL}));
    let token = fixture.mail_token(&client, "reset");
    let start = Barrier::new(2);
    // Either contender may win. Assert the observed status multiset below.
    let mut statuses = thread::scope(|scope| {
        let redeem = || {
            let mut client = client.clone();
            let body = json!({"token": token, "newPassword": password()}).to_string();
            start.wait();
            client.reset_status(&body)
        };
        let first = scope.spawn(redeem);
        let second = scope.spawn(redeem);
        [first.join().unwrap(), second.join().unwrap()]
    });
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 400]);
}

#[test]
#[ignore = "requires pinned Node/pnpm dependencies"]
fn normal_entry_fails_closed_without_owner_configuration() {
    support::check_toolchain();
    let executable = support::read_output(&directory(), "node", &["-p", "process.execPath"]);
    let mut child = support::command(&directory(), executable.trim(), &["server.ts"])
        .env_clear()
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the normal account entry point");
    if wait_for_exit(&mut child, Duration::from_secs(5)).is_none() {
        let _ = child.kill();
        let _ = child.wait();
        panic!("Account server did not exit without owner configuration");
    }
    let output = child.wait_with_output().expect("read startup result");
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("Unable to start."));
}

#[test]
#[ignore = "requires pinned Node/pnpm dependencies and disposable loopback ports"]
fn request_limits_preserve_availability_after_oversized_and_malformed_json() {
    let mut fixture = Fixture::spawn(None);
    let mut client = fixture.start();
    for body in [
        "{".to_owned(),
        json!({"data": "x".repeat(8192)}).to_string(),
    ] {
        client.raw("/sign-up/email", &body, 400);
    }
    assert!(client.session().is_null());
}

#[test]
#[ignore = "requires pinned Node/pnpm dependencies and disposable loopback ports"]
fn owner_configuration_and_in_process_clock_and_warning_checks() {
    support::check_toolchain();
    support::run(&directory(), support::PNPM, &["test"]);
}
