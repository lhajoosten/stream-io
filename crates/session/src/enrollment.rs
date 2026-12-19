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
        self.validate_leaves(&provider)?;
        let local = EndEntityCert::try_from(&self.identity)?;
        if sha256(local.subject_public_key_info().as_ref()) == self.peer_key()? {
            return Err("devices must have separate keys".into());
        }
        rustls::sign::CertifiedKey::from_der(vec![self.identity.clone()], self.key()?, &provider)?
            .keys_match()?;
        Ok(())
    }

    fn validate_leaves(&self, provider: &rustls::crypto::CryptoProvider) -> Result<()> {
        let roots = self.roots()?;
        let (host, laptop) = self.ordered();
        for (leaf, role, ip) in [
            (host, Role::Host, self.host.ip()),
            (laptop, Role::Laptop, IpAddr::V4(self.client_ip)),
        ] {
            #[cfg(windows)]
            if !stream_io_windows::key_usage::signature_only(leaf) {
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

    // Only local owner dialogs get the two endpoints and the full public
    // fingerprints. Never include these in titles, logs, or diagnostics.
    #[cfg(any(feature = "loopback-fixture", all(windows, feature = "live-test")))]
    pub(super) fn fingerprints(&self) -> String {
        let (host, laptop) = self.ordered();
        format!(
            "Gaming PC (server) {}\n{}\n\nLaptop (client) {}\n{}\n\nPrivate CA\n{}",
            self.host,
            fingerprint(host),
            self.client_ip,
            fingerprint(laptop),
            fingerprint(&self.root)
        )
    }

    #[cfg(feature = "loopback-fixture")]
    fn prompt(&self) -> String {
        format!(
            "Approve this {} for a connection test? No media or input.\n\n\
            Verify both addresses and compare EVERY SHA-256 group on both devices. \
            Choose No if anything differs.\n\n{}",
            self.role.peer(),
            self.fingerprints()
        )
    }
}

#[cfg(any(
    feature = "loopback-fixture",
    all(feature = "live-test", any(windows, test))
))]
pub(super) fn fingerprint(bytes: &[u8]) -> String {
    sha256(bytes)
        .chunks(4)
        .map(|part| part.iter().map(|b| format!("{b:02X}")).collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Declined,
    Approved,
    Revoked,
}

impl Role {
    #[cfg(any(test, all(windows, not(feature = "loopback-fixture"))))]
    pub(crate) fn prerequisites(self) -> String {
        let instructions = match self {
            Self::Host => "Gaming PC · Choose Wait for laptop only after both devices are paired.",
            Self::Laptop => "Laptop · Choose Connect only after both devices are paired.",
        };
        format!(
            "{instructions}\n\nFor a new pairing, open First Run (stream-io-first-run.exe) on both Windows devices on the same private LAN. Choose Gaming PC → Show code, then Laptop → Enter code. Compare the safety number and addresses before approving on each device.\n\nScreen sharing, audio and input stay off."
        )
    }

    fn peer(self) -> &'static str {
        match self {
            Self::Host => "laptop",
            Self::Laptop => "gaming PC",
        }
    }

    fn status(self, message: &str) -> String {
        let device = match self {
            Self::Host => "Gaming PC (host)",
            Self::Laptop => "Laptop (client)",
        };
        format!(
            "{device} — {message}\n\n\
            The other device’s approval and availability are unchecked. This window won’t connect."
        )
    }

    fn approval_saved(self) -> String {
        self.status(match self {
            Self::Host => {
                "Approval saved here.\n\nCheck local approval under Native session (no media) on the laptop. \
                Once both devices approve, open stream-io-host.exe on this PC for the connection test."
            }
            Self::Laptop => {
                "Approval saved here.\n\nCheck Stream I/O Pair on the gaming PC. \
                Once both devices approve and the PC is waiting, choose Connect to paired gaming PC on this laptop."
            }
        })
    }

    fn revoked(self) -> String {
        self.status(&format!(
            "Pairing revoked here.\n\nOpen First Run on both devices to pair with a fresh code. It creates a new {} key.",
            self.peer()
        ))
    }

    fn progress(self, saved: Option<&policy::Policy>) -> String {
        let (status, action) = match saved {
            Some(p) if p.active => (self.approval_saved(), "revocation"),
            #[cfg(not(feature = "loopback-fixture"))]
            Some(_) => return self.revoked(),
            #[cfg(not(feature = "loopback-fixture"))]
            None => return self.status("No approval saved here. Open First Run on both devices and pair with a code."),
            #[cfg(feature = "loopback-fixture")]
            Some(_) => (self.revoked(), "a new approval"),
            #[cfg(feature = "loopback-fixture")]
            None => (
                self.status(&format!(
                    "No approval saved here.\n\nHave the {} ready to compare addresses and fingerprints.",
                    self.peer()
                )),
                "approval",
            ),
        };
        format!(
            "{status}\n\nContinue to review {action}? Choose No to close without changes. \
            Reopen pairing to resume from the last saved decision."
        )
    }
}

impl Change {
    pub fn guidance(&self, role: Role) -> Option<String> {
        match self {
            Self::Declined => None,
            Self::Approved => Some(role.approval_saved()),
            Self::Revoked => Some(role.revoked()),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReviewError {
    Unreadable,
    Changed,
    Failed,
}

impl ReviewError {
    pub fn guidance(&self, role: Role) -> String {
        role.status(match self {
            Self::Unreadable => {
                "Cannot read local pairing status.\n\nKeep both apps offline and check the owner-only profile. \
                Do not delete pairing files."
            }
            Self::Changed => {
                "Pairing changed during review.\n\nReopen pairing to check the latest local status."
            }
            Self::Failed => {
                "Pairing change failed.\n\nStop both apps and do not reconnect. \
                Check the owner-only profile and retry any failed revocation."
            }
        })
    }
}

fn checked_snapshot(dir: &Path, role: Role) -> Result<Option<policy::Policy>> {
    super::check_storage(dir)?;
    policy::snapshot(dir, role)
}

/// Entry point for the local owner dialogs. Progress only reads saved policy.
/// Only an active approval can be revoked. Neither dialog holds a lock.
/// Disposable profile approval is available only in the loopback fixture.
pub fn guided_review(
    dir: &Path,
    role: Role,
    proceed: impl FnOnce(&str) -> bool,
    confirm: impl FnOnce(&str) -> bool,
) -> std::result::Result<Change, ReviewError> {
    let before = checked_snapshot(dir, role).map_err(|_| ReviewError::Unreadable)?;
    if !proceed(&role.progress(before.as_ref())) {
        return Ok(Change::Declined);
    }
    // Compare the entire record. A replacement can have the same active flag.
    if checked_snapshot(dir, role).map_err(|_| ReviewError::Unreadable)? != before {
        return Err(ReviewError::Changed);
    }
    confirm_change(dir, role, before, confirm).map_err(|_| ReviewError::Failed)
}

/// Only an explicit local owner action may call this function. Revocation
/// must remain possible when a credential has expired or been removed.
pub fn review(dir: &Path, role: Role, confirm: impl FnOnce(&str) -> bool) -> Result<Change> {
    confirm_change(dir, role, checked_snapshot(dir, role)?, confirm)
}

fn confirm_change(
    dir: &Path,
    role: Role,
    before: Option<policy::Policy>,
    confirm: impl FnOnce(&str) -> bool,
) -> Result<Change> {
    if before.as_ref().is_some_and(|p| p.active) {
        if !confirm(
            "Revoke this pairing and end any active connection? Pairing again requires a new peer key.",
        ) {
            return Ok(Change::Declined);
        }
        policy::commit(dir, role, before, None)?;
        Ok(Change::Revoked)
    } else {
        // Only the isolated loopback harness may pre-load a disposable
        // profile. Installed apps can establish trust only in First Run.
        #[cfg(not(feature = "loopback-fixture"))]
        return Err("new pairings require First Run".into());
        #[cfg(feature = "loopback-fixture")]
        {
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_roles_explain_the_local_requirements_and_where_to_continue() {
        for (role, next) in [
            (
                Role::Host,
                "Gaming PC · Choose Wait for laptop only after both devices are paired.",
            ),
            (
                Role::Laptop,
                "Laptop · Choose Connect only after both devices are paired.",
            ),
        ] {
            let guide = role.prerequisites();
            assert_eq!(guide.lines().next(), Some(next));
            for step in [
                "Windows",
                "private LAN",
                "First Run",
                "Show code",
                "Enter code",
                "safety number",
                "Screen sharing, audio and input stay off",
            ] {
                assert!(guide.contains(step));
            }
            #[cfg(not(feature = "loopback-fixture"))]
            assert!(
                role.progress(None)
                    .contains("Open First Run on both devices")
            );
        }
    }

    #[cfg(not(feature = "loopback-fixture"))]
    #[test]
    fn production_review_cannot_grant_trust_from_an_unapproved_profile() {
        for role in [Role::Host, Role::Laptop] {
            let error = confirm_change(Path::new("unused"), role, None, |_| {
                panic!("unexpected approval prompt")
            })
            .unwrap_err();
            assert_eq!(error.to_string(), "new pairings require First Run");
        }
    }
}
