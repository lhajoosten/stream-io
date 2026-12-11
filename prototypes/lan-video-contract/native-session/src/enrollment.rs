use super::{Profile, Result, policy};
use policy::sha256;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use std::{net::IpAddr, path::Path};
use webpki::{EndEntityCert, ExtendedKeyUsageValidator, KeyPurposeIdIter, KeyUsage};

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Role {
    Host = 1,
    Laptop = 2,
}

impl ExtendedKeyUsageValidator for Role {
    fn validate(
        &self,
        mut usages: KeyPurposeIdIter<'_, '_>,
    ) -> std::result::Result<(), webpki::Error> {
        let expected = match self {
            Self::Host => KeyUsage::SERVER_AUTH_REPR,
            Self::Laptop => KeyUsage::CLIENT_AUTH_REPR,
        };
        // Require an explicit single role, including when both IPs coincide in CI.
        if usages
            .next()
            .transpose()?
            .is_some_and(|id| id.to_decoded_oid() == expected)
            && usages.next().is_none()
        {
            Ok(())
        } else {
            Err(webpki::Error::ExtensionValueInvalid)
        }
    }
}

impl Profile {
    fn ordered(&self) -> (&CertificateDer<'static>, &CertificateDer<'static>) {
        match self.role {
            Role::Host => (&self.identity, &self.peer),
            Role::Laptop => (&self.peer, &self.identity),
        }
    }

    pub(super) fn validate(&self) -> Result<()> {
        let provider = rustls::crypto::ring::default_provider();
        let roots = self.roots()?;
        let (host, laptop) = self.ordered();
        for (leaf, role, ip) in [
            (host, Role::Host, self.host.ip()),
            (laptop, Role::Laptop, IpAddr::V4(self.client_ip)),
        ] {
            #[cfg(windows)]
            if !super::key_usage::signature_only(leaf) {
                return Err("invalid signing key usage".into());
            }
            let cert = EndEntityCert::try_from(leaf)?;
            cert.verify_for_usage(
                provider.signature_verification_algorithms.all,
                &roots.roots,
                &[],
                UnixTime::now(),
                role,
                None,
                None,
            )?;
            cert.verify_is_valid_for_subject_name(&ServerName::IpAddress(ip.into()))?;
        }
        let local = EndEntityCert::try_from(&self.identity)?;
        if sha256(local.subject_public_key_info().as_ref()) == self.peer_key()? {
            return Err("devices must have separate keys".into());
        }
        rustls::sign::CertifiedKey::from_der(vec![self.identity.clone()], self.key()?, &provider)?
            .keys_match()?;
        Ok(())
    }

    pub(super) fn binding(&self) -> [u8; 32] {
        let mut bytes = vec![self.role as u8];
        bytes.extend(sha256(&self.root));
        bytes.extend(sha256(&self.identity));
        bytes.extend(sha256(&self.peer));
        bytes.extend(self.host.to_string().bytes());
        bytes.extend(self.client_ip.octets());
        sha256(&bytes)
    }

    pub(super) fn peer_key(&self) -> Result<[u8; 32]> {
        Ok(sha256(
            EndEntityCert::try_from(&self.peer)?
                .subject_public_key_info()
                .as_ref(),
        ))
    }

    // Only the owner dialog gets the two endpoints and the full public
    // fingerprints. Never include these in titles, logs, or diagnostics.
    fn prompt(&self) -> String {
        let (host, laptop) = self.ordered();
        let peer = match self.role {
            Role::Host => "laptop",
            Role::Laptop => "gaming PC",
        };
        let fingerprint = |cert: &[u8]| -> String {
            sha256(cert)
                .chunks(4)
                .map(|part| part.iter().map(|b| format!("{b:02X}")).collect::<String>())
                .collect::<Vec<_>>()
                .join(" ")
        };
        format!(
            "Approve this {peer} for a connection test? No media or input.\n\n\
            Verify both addresses and compare EVERY SHA-256 group on both devices. \
            Choose No if anything differs.\n\n\
            Gaming PC (server) {}\n{}\n\nLaptop (client) {}\n{}\n\nPrivate CA\n{}",
            self.host,
            fingerprint(host),
            self.client_ip,
            fingerprint(laptop),
            fingerprint(&self.root)
        )
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Declined,
    Approved,
    Revoked,
}

/// Only an explicit local owner action may call this function. Revocation
/// must remain possible when a credential has expired or been removed.
pub fn review(dir: &Path, role: Role, confirm: impl FnOnce(&str) -> bool) -> Result<Change> {
    super::check_storage(dir)?;
    let before = policy::snapshot(dir, role)?;
    if before.as_ref().is_some_and(|p| p.active) {
        if !confirm(
            "Revoke this pairing and end any active connection? Pairing again requires a new peer key.",
        ) {
            return Ok(Change::Declined);
        }
        policy::commit(dir, role, before, None)?;
        Ok(Change::Revoked)
    } else {
        let proposed = Profile::load(dir, role)?;
        if !confirm(&proposed.prompt()) {
            return Ok(Change::Declined);
        }
        if Profile::load(dir, role)?.binding() != proposed.binding() {
            return Err("candidate changed during review".into());
        }
        policy::commit(dir, role, before, Some(&proposed))?;
        Ok(Change::Approved)
    }
}
