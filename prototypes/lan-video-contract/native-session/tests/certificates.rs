//! Test-only identities for the disposable Python loopback runners.
#![cfg(all(feature = "loopback-fixture", feature = "live-test"))]

use rcgen::{
    BasicConstraints, CertificateParams, CertifiedIssuer, DnType,
    ExtendedKeyUsagePurpose::{ClientAuth, ServerAuth},
    IsCa, KeyPair, KeyUsagePurpose, PKCS_ECDSA_P256_SHA256, SanType,
};
use std::{env, fs::File, io::Write, path::PathBuf};
use time::{Duration, OffsetDateTime};
use zeroize::Zeroizing;

fn key() -> Zeroizing<KeyPair> {
    Zeroizing::new(KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap())
}

#[test]
#[ignore = "requires a private temporary directory from run_owned_pair.prepare"]
fn generate() {
    let dir = PathBuf::from(env::var_os("STREAM_IO_FIXTURE_ROOT").unwrap());
    assert!(dir.is_absolute() && dir.is_dir() && !dir.is_symlink());
    let write = |name: &str, data: &[u8]| {
        let mut options = File::options();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options
            .write(true)
            .create_new(true)
            .open(dir.join(name))
            .unwrap()
            .write_all(data)
            .unwrap();
    };

    let now = OffsetDateTime::now_utc();
    let mut ca = CertificateParams::default();
    ca.not_before = now - Duration::minutes(5);
    ca.not_after = now + Duration::days(1);
    ca.distinguished_name
        .push(DnType::CommonName, "stream-io-loopback-test-ca");
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    ca.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    let ca_key = key();
    let issuer = CertifiedIssuer::self_signed(ca.clone(), &*ca_key).unwrap();
    write("root.der", issuer.der());

    let mut laptop = CertificateParams::new(vec!["127.0.0.1".into()]).unwrap();
    laptop.not_before = ca.not_before;
    laptop.not_after = ca.not_after;
    laptop
        .distinguished_name
        .push(DnType::CommonName, "fixture");
    laptop.is_ca = IsCa::ExplicitNoCa;
    laptop.use_authority_key_identifier_extension = true;
    laptop.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    laptop.extended_key_usages = vec![ClientAuth];
    let mut host = laptop.clone();
    host.extended_key_usages = vec![ServerAuth];

    let issue = |name: &str,
                 serial: u64,
                 mut params: CertificateParams,
                 key: &KeyPair,
                 signer: &CertifiedIssuer<'_, &KeyPair>| {
        params.serial_number = Some(serial.into());
        let cert = params.signed_by(key, signer).unwrap();
        write(&format!("{name}.der"), cert.der());
        write(&format!("{name}-key.der"), key.serialized_der());
    };
    let laptop_key = key();
    issue("host", 1, host.clone(), &key(), &issuer);
    issue("laptop", 2, laptop.clone(), &laptop_key, &issuer);
    issue("alternate-host", 3, host.clone(), &key(), &issuer);
    issue("alternate-laptop", 4, laptop.clone(), &key(), &issuer);

    host.subject_alt_names = vec![SanType::IpAddress("127.0.0.2".parse().unwrap())];
    issue("wrong-san", 5, host, &key(), &issuer);
    let mut expired = laptop.clone();
    expired.not_before = now - Duration::days(2);
    expired.not_after = now - Duration::days(1);
    issue("expired", 6, expired, &key(), &issuer);
    issue("reissued", 7, laptop.clone(), &laptop_key, &issuer);
    let mut dual = laptop.clone();
    dual.extended_key_usages.push(ServerAuth);
    issue("dual", 8, dual, &key(), &issuer);
    let other_key = key();
    let foreign = CertifiedIssuer::self_signed(ca, &*other_key).unwrap();
    issue("foreign", 9, laptop.clone(), &key(), &foreign);
    laptop.key_usages = vec![KeyUsagePurpose::KeyAgreement];
    issue("wrong-key-usage", 10, laptop, &key(), &issuer);
}
