//! One-time credentials for code pairing. Only the public request and signed
//! certificate bundle cross the authenticated channel. No private draft files.
use super::{
    Endpoints, KEY, Preparation, Profile, Result, Role, existing_file, policy, write_profile,
};
use crate::allowed_pair;
use rcgen::{
    BasicConstraints, CertificateParams, CertifiedIssuer, DnType, ExtendedKeyUsagePurpose, IsCa,
    KeyPair, KeyUsagePurpose, PKCS_ECDSA_P256_SHA256, PublicKeyData, SanType, SignatureAlgorithm,
    SigningKey,
};
use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};
use rustls::pki_types::CertificateDer;
use std::{net::IpAddr, path::Path};
use time::{Duration, OffsetDateTime};
use zeroize::Zeroizing;

const REQUEST_CONTEXT: &[u8] = b"Stream IO pair v1 laptop request\0";
const BUNDLE_CONTEXT: &[u8] = b"Stream IO pair v1 host bundle\0";
const POINT: usize = 65; // uncompressed SEC1 P-256 point
const MAX_SIGNATURE: usize = 72; // DER ECDSA P-256
const MAX_CERT: usize = 4096;

fn key() -> Result<Zeroizing<KeyPair>> {
    Ok(Zeroizing::new(KeyPair::generate_for(
        &PKCS_ECDSA_P256_SHA256,
    )?))
}

pub(super) struct Laptop(Zeroizing<KeyPair>);

impl Laptop {
    pub(super) fn new() -> Result<Self> {
        Ok(Self(key()?))
    }

    pub(super) fn request(&self) -> Result<Vec<u8>> {
        let point = self.0.der_bytes();
        let proof = self.0.sign(&[REQUEST_CONTEXT, point].concat())?;
        Ok([point, &proof].concat())
    }

    pub(super) fn finish(self, dir: &Path, endpoints: Endpoints, bundle: &[u8]) -> Result<Profile> {
        if !allowed_pair(endpoints.host, endpoints.client) {
            return Err("invalid pairing addresses".into());
        }
        let mut rest = bundle;
        let root = certificate(&mut rest)?;
        let peer = certificate(&mut rest)?;
        let identity = certificate(&mut rest)?;
        if rest.is_empty() || rest.len() > MAX_SIGNATURE {
            return Err("invalid bundle signature".into());
        }
        // The signed bytes include our freshly generated public key via the
        // client leaf. Profile::validate also requires the local key to match.
        let signed = &bundle[..bundle.len() - rest.len()];
        webpki::EndEntityCert::try_from(&peer)?.verify_signature(
            webpki::ring::ECDSA_P256_SHA256,
            &[BUNDLE_CONTEXT, signed].concat(),
            rest,
        )?;
        let profile = Profile {
            dir: dir.into(),
            role: Role::Laptop,
            host: endpoints.host,
            client_ip: endpoints.client,
            root,
            identity,
            peer,
            key: self.0.serialize_der(),
        };
        profile.validate()?;
        Ok(profile)
    }
}

fn certificate(bytes: &mut &[u8]) -> Result<CertificateDer<'static>> {
    let len = u16::from_be_bytes(bytes.split_off(..2).ok_or("short bundle")?.try_into()?) as usize;
    if !(1..=MAX_CERT).contains(&len) {
        return Err("invalid certificate length".into());
    }
    Ok(bytes
        .split_off(..len)
        .ok_or("truncated certificate")?
        .to_vec()
        .into())
}

// Never accept a peer-supplied CSR, algorithm identifier or extension.
// ring checks the curve point as part of verifying proof of possession.
struct LaptopPoint<'a>(&'a [u8]);

impl PublicKeyData for LaptopPoint<'_> {
    fn der_bytes(&self) -> &[u8] {
        self.0
    }
    fn algorithm(&self) -> &'static SignatureAlgorithm {
        &PKCS_ECDSA_P256_SHA256
    }
}

fn params(now: OffsetDateTime, name: &str) -> CertificateParams {
    let mut params = CertificateParams::default();
    params.not_before = now - Duration::minutes(5);
    params.not_after = params.not_before + Duration::days(7);
    params.distinguished_name.push(DnType::CommonName, name);
    params
}

fn leaf(now: OffsetDateTime, role: Role, ip: IpAddr) -> CertificateParams {
    let (name, purpose) = match role {
        Role::Host => ("Stream IO gaming PC", ExtendedKeyUsagePurpose::ServerAuth),
        Role::Laptop => ("Stream IO laptop", ExtendedKeyUsagePurpose::ClientAuth),
    };
    let mut params = params(now, name);
    params.is_ca = IsCa::ExplicitNoCa;
    params.key_usages.push(KeyUsagePurpose::DigitalSignature);
    params.extended_key_usages.push(purpose);
    params.subject_alt_names.push(SanType::IpAddress(ip));
    params
}

pub(super) fn issue(
    dir: &Path,
    endpoints: Endpoints,
    request: &[u8],
) -> Result<(Profile, Vec<u8>)> {
    if !allowed_pair(endpoints.host, endpoints.client)
        || !(POINT + 1..=POINT + MAX_SIGNATURE).contains(&request.len())
    {
        return Err("invalid pairing request".into());
    }
    let (point, proof) = request.split_at(POINT);
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, point)
        .verify(&[REQUEST_CONTEXT, point].concat(), proof)
        .map_err(|_| "invalid laptop proof")?;

    let now = OffsetDateTime::now_utc();
    let mut ca = params(now, "Stream IO pair CA");
    ca.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    ca.key_usages.push(KeyUsagePurpose::KeyCertSign);
    let ca_key = key()?;
    let issuer = CertifiedIssuer::self_signed(ca, &*ca_key)?;
    let host_key = key()?;
    let host = leaf(now, Role::Host, endpoints.host.ip()).signed_by(&*host_key, &issuer)?;
    let laptop =
        leaf(now, Role::Laptop, endpoints.client.into()).signed_by(&LaptopPoint(point), &issuer)?;
    let profile = Profile {
        dir: dir.into(),
        role: Role::Host,
        host: endpoints.host,
        client_ip: endpoints.client,
        root: issuer.der().clone(),
        identity: host.der().clone(),
        peer: laptop.der().clone(),
        key: host_key.serialize_der(),
    };
    profile.validate()?;

    let bundle = bundle(&profile, &host_key)?;
    Ok((profile, bundle))
}

fn bundle(profile: &Profile, host_key: &KeyPair) -> Result<Vec<u8>> {
    let mut bundle = Vec::new();
    for cert in [&profile.root, &profile.identity, &profile.peer] {
        if cert.len() > MAX_CERT {
            return Err("certificate too large".into());
        }
        bundle.extend(u16::try_from(cert.len())?.to_be_bytes());
        bundle.extend_from_slice(cert);
    }
    bundle.extend(host_key.sign(&[BUNDLE_CONTEXT, &bundle].concat())?);
    Ok(bundle)
}

pub(super) fn check_draft(draft: &Preparation) -> Result<()> {
    if Preparation::prior_approval(&draft.dir, draft.role)? != draft.before {
        return Err(Box::new(crate::SessionFailure::ApprovalChanged));
    }
    // Refuse conflicting files before creating the permanent lock. Never
    // discard a stage left by an interrupted write to force an approval.
    for name in [
        KEY,
        "identity.der",
        "peer.der",
        "root.der",
        "host-address.txt",
        "client-ip.txt",
    ] {
        if existing_file(&draft.dir.join(name))? && draft.before.is_none() {
            return Err("unreviewed local credentials".into());
        }
        if existing_file(&draft.dir.join(format!("{name}.new")))? {
            return Err("interrupted credential installation".into());
        }
    }
    Ok(())
}

pub(super) fn install(draft: &Preparation, profile: &Profile) -> Result<()> {
    if profile.dir != draft.dir
        || profile.role != draft.role
        || !allowed_pair(profile.host, profile.client_ip)
    {
        return Err("invalid local pairing".into());
    }
    profile.validate()?;
    check_draft(draft)?;
    policy::commit_with(
        &draft.dir,
        policy::CommitContext {
            role: draft.role,
            mode: policy::LockMode::Try,
        },
        draft.before.clone(),
        Some(profile),
        || write_profile(&draft.dir, profile),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Change, SavedPc,
        first_run::tests::{Lab, addresses, candidates},
        review,
    };
    use std::fs;

    #[test]
    fn both_leaf_certificates_expire_within_seven_days() {
        use rustls::pki_types::UnixTime;
        let lab = Lab::new();
        let (server, client) = candidates(&lab.begin(Role::Host), &lab.begin(Role::Laptop));
        let future = UnixTime::since_unix_epoch(std::time::Duration::from_secs(
            UnixTime::now().as_secs() + 7 * 86400,
        ));
        let algorithms = rustls::crypto::ring::default_provider().signature_verification_algorithms;
        for profile in [server, client] {
            let leaf = webpki::EndEntityCert::try_from(&profile.identity).unwrap();
            assert!(matches!(
                leaf.verify_for_usage(
                    algorithms.all,
                    &profile.roots().unwrap().roots,
                    &[],
                    future,
                    profile.role,
                    None,
                    None,
                ),
                Err(webpki::Error::CertExpired { .. })
            ));
        }
    }

    #[test]
    fn rejects_invalid_points_proofs_extensions_and_substituted_replies() {
        let lab = Lab::new();
        let host = lab.begin(Role::Host);
        let laptop = lab.begin(Role::Laptop);
        let endpoints = addresses();
        let local = Laptop::new().unwrap();
        let request = local.request().unwrap();
        let mut bad = endpoints;
        bad.host.set_port(0);
        assert!(issue(&host.dir, bad, &request).is_err());
        bad = endpoints;
        bad.client = std::net::Ipv4Addr::new(203, 0, 113, 1);
        assert!(issue(&host.dir, bad, &request).is_err());
        let (_, bundle) = issue(&host.dir, endpoints, &request).unwrap();
        let mut invalid = request.clone();
        invalid[0] = 0;
        let mut unsigned = request.clone();
        unsigned[POINT] ^= 1;
        let mut extended = request.clone();
        extended.extend(b"CA:TRUE");
        for bad in [&[][..], &request[..POINT], &invalid, &unsigned, &extended] {
            assert!(issue(&host.dir, endpoints, bad).is_err());
        }
        let mut forged = bundle.clone();
        *forged.last_mut().unwrap() ^= 1;
        assert!(local.finish(&laptop.dir, endpoints, &forged).is_err());
        for malformed in [&[][..], &[0xff, 0xff], &bundle[..8], &bundle] {
            assert!(
                Laptop::new()
                    .unwrap()
                    .finish(&laptop.dir, endpoints, malformed)
                    .is_err()
            );
        }
        for draft in [&host, &laptop] {
            assert!(!draft.dir.with_file_name("Exchange").exists());
            assert!(!draft.dir.join("Pending").exists());
            assert!(!draft.dir.join(KEY).exists());
            assert!(!draft.dir.join("pair.lock").exists());
        }
    }

    #[test]
    fn old_files_are_ignored_and_revoked_keys_stay_blocked() {
        let lab = Lab::new();
        let host = lab.begin(Role::Host);
        let laptop = lab.begin(Role::Laptop);
        let (server, client) = candidates(&host, &laptop);
        assert!(install(&host, &client).is_err());
        for (draft, profile) in [(&host, &server), (&laptop, &client)] {
            let partial = draft.dir.join("Pending");
            let exchange = draft.dir.with_file_name("Exchange");
            // Incompatible legacy paths must never be opened, used or replaced.
            fs::write(&partial, b"unfinished").unwrap();
            fs::write(&exchange, b"old public files").unwrap();
            check_draft(draft).unwrap();
            install(draft, profile).unwrap();
            assert!(fs::read(&partial).unwrap() == b"unfinished");
            assert!(fs::read(&exchange).unwrap() == b"old public files");
            assert!(SavedPc::for_role(&draft.dir, draft.role).checked_here(&draft.dir));
            assert!(install(draft, profile).is_err());
        }
        #[cfg(feature = "loopback-fixture")]
        crate::first_run::tests::handshake(&host.dir, &laptop.dir);

        assert_eq!(
            review(&host.dir, Role::Host, |_| true).unwrap(),
            Change::Revoked
        );
        let (replacement, _) = candidates(&host, &laptop);
        assert!(install(&host, &replacement).is_err());
        drop(host);
        let fresh = lab.begin(Role::Host);
        assert!(install(&fresh, &server).is_err());
        install(&fresh, &replacement).unwrap();
        assert!(server.try_authorized(|| Ok(())).is_err());
        replacement.try_authorized(|| Ok(())).unwrap();
    }

    #[test]
    fn interrupted_or_unreviewed_pair_files_block_new_installation() {
        let lab = Lab::new();
        let host = lab.begin(Role::Host);
        let laptop = lab.begin(Role::Laptop);
        let (server, client) = candidates(&host, &laptop);
        let stage = host.dir.join("pair.next");
        fs::write(&stage, b"interrupted policy").unwrap();
        assert!(install(&host, &server).is_err());
        assert!(!host.dir.join(KEY).exists());
        assert!(fs::read(&stage).unwrap() == b"interrupted policy");
        fs::remove_file(stage).unwrap();
        for (draft, profile, name) in [(&host, &server, "peer.der.new"), (&laptop, &client, KEY)] {
            let path = draft.dir.join(name);
            fs::write(&path, b"keep").unwrap();
            assert!(install(draft, profile).is_err());
            assert!(fs::read(path).unwrap() == b"keep");
            assert!(!draft.dir.join("pair.lock").exists());
        }
    }
}
