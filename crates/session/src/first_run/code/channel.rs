//! A single SPAKE2 exchange, never retried. A is the gaming PC, B the
//! laptop. No public credentials or UI prompt until mutual key confirmation.
use super::{AUTH, Endpoints, Outcome, Role, wire::Wire};
use ring::{
    aead::{self, BoundKey},
    hkdf, hmac,
};
use spake2::{Ed25519Group as Group25519, Group, Identity, Password, Spake2};

const LIMIT: usize = 16 * 1024;
const CIPHER: &aead::Algorithm = &aead::CHACHA20_POLY1305;

// RustCrypto spake2 0.4 decompresses Edwards points but does not check
// canonical encodings, subgroup membership or an identity after unmasking.
// The two pinned asymmetric masks must themselves have prime order (test).
fn validate_share(message: &[u8; 33], role: Role, pin: &Password) -> Outcome<()> {
    let mask = match (role, message[0]) {
        (Role::Host, b'B') => Group25519::const_n(),
        (Role::Laptop, b'A') => Group25519::const_m(),
        _ => return Err(AUTH),
    };
    let point = Group25519::bytes_to_element(&message[1..]).ok_or(AUTH)?;
    if point.compress().as_bytes() != &message[1..]
        || point.is_small_order()
        || !point.is_torsion_free()
        || (point - mask * Group25519::hash_to_scalar(pin)).is_small_order()
    {
        return Err(AUTH);
    }
    Ok(())
}

fn mac_key(prk: &hkdf::Prk, label: &[u8]) -> Outcome<hmac::Key> {
    Ok(prk
        .expand(&[label], hmac::HMAC_SHA256)
        .map_err(|_| AUTH)?
        .into())
}

fn traffic_key(prk: &hkdf::Prk, label: &[u8]) -> Outcome<aead::UnboundKey> {
    Ok(prk.expand(&[label], CIPHER).map_err(|_| AUTH)?.into())
}

// A fresh key for each direction and attempt. The implicit counter binds
// record order and cannot wrap. A failed operation terminates the exchange.
struct Counter(u32);

impl aead::NonceSequence for Counter {
    fn advance(&mut self) -> Result<aead::Nonce, ring::error::Unspecified> {
        self.0 = self.0.checked_add(1).ok_or(ring::error::Unspecified)?;
        let mut bytes = [0; aead::NONCE_LEN];
        bytes[8..].copy_from_slice(&self.0.to_be_bytes());
        Ok(aead::Nonce::assume_unique_for_key(bytes))
    }
}

#[derive(Clone, Copy)]
#[repr(u8)]
pub(super) enum Message {
    Request = 1,
    Bundle,
    Commitment,
    Reveal,
    Approval,
    Saved,
    Receipt,
}

pub(super) struct Channel<'a> {
    pub(super) wire: Wire<'a>,
    send_key: aead::SealingKey<Counter>,
    receive_key: aead::OpeningKey<Counter>,
    pub(super) comparison: hmac::Key,
}

fn confirm_keys(
    wire: &Wire<'_>,
    prk: &hkdf::Prk,
    transcript: &[u8],
    role: Role,
) -> Outcome<(aead::UnboundKey, aead::UnboundKey)> {
    let host_confirmation = mac_key(prk, b"host confirmation")?;
    let laptop_confirmation = mac_key(prk, b"laptop confirmation")?;
    let prove = |key| wire.send(hmac::sign(key, transcript).as_ref());
    let verify = |key| {
        let mut proof = [0; 32];
        wire.receive(&mut proof)?;
        hmac::verify(key, transcript, &proof).map_err(|_| AUTH)
    };
    let host_key = traffic_key(prk, b"host traffic")?;
    let laptop_key = traffic_key(prk, b"laptop traffic")?;
    let (send, receive) = match role {
        Role::Host => {
            verify(&laptop_confirmation)?;
            prove(&host_confirmation)?;
            (host_key, laptop_key)
        }
        Role::Laptop => {
            prove(&laptop_confirmation)?;
            verify(&host_confirmation)?;
            (laptop_key, host_key)
        }
    };
    Ok((send, receive))
}

impl<'a> Channel<'a> {
    pub(super) fn open(
        wire: Wire<'a>,
        endpoints: Endpoints,
        role: Role,
        pin: &str,
    ) -> Outcome<Self> {
        wire.check()?;
        let pin = Password::new(pin);
        let host_id = Identity::new(format!("StreamIO/pair/1/host/{}", endpoints.host).as_bytes());
        let laptop_id =
            Identity::new(format!("StreamIO/pair/1/laptop/{}", endpoints.client).as_bytes());
        let (exchange, ours) = match role {
            Role::Host => Spake2::<Group25519>::start_a(&pin, &host_id, &laptop_id),
            Role::Laptop => Spake2::<Group25519>::start_b(&pin, &host_id, &laptop_id),
        };
        wire.send(&ours)?;
        let mut peer = [0; 33];
        wire.receive(&mut peer)?;
        validate_share(&peer, role, &pin)?;
        // SPAKE2 binds the password, both versioned identities and both
        // shares in A/B order. Use the same order for explicit confirmation.
        let shared = exchange.finish(&peer).map_err(|_| AUTH)?;
        let shares = match role {
            Role::Host => [ours.as_slice(), &peer],
            Role::Laptop => [&peer[..], ours.as_slice()],
        };
        let transcript = [
            host_id.as_slice(),
            b"\0",
            laptop_id.as_slice(),
            b"\0",
            shares[0],
            shares[1],
        ]
        .concat();
        let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &transcript).extract(&shared);
        let (send, receive) = confirm_keys(&wire, &prk, &transcript, role)?;
        Ok(Self {
            wire,
            send_key: aead::SealingKey::new(send, Counter(0)),
            receive_key: aead::OpeningKey::new(receive, Counter(0)),
            comparison: mac_key(&prk, b"owner comparison")?,
        })
    }

    pub(super) fn send(&mut self, message: Message, data: &[u8]) -> Outcome<()> {
        if data.len() > LIMIT {
            return Err(AUTH);
        }
        let mut sealed = data.to_vec();
        self.send_key
            .seal_in_place_append_tag(aead::Aad::from([message as u8]), &mut sealed)
            .map_err(|_| AUTH)?;
        let len = u16::try_from(sealed.len()).map_err(|_| AUTH)?;
        self.wire.send(&len.to_be_bytes())?;
        self.wire.send(&sealed)
    }

    pub(super) fn receive(&mut self, message: Message) -> Outcome<Vec<u8>> {
        let mut len = [0; 2];
        self.wire.receive(&mut len)?;
        let len = usize::from(u16::from_be_bytes(len));
        if !(CIPHER.tag_len()..=LIMIT + CIPHER.tag_len()).contains(&len) {
            return Err(AUTH);
        }
        let mut sealed = vec![0; len];
        self.wire.receive(&mut sealed)?;
        let data = self
            .receive_key
            .open_in_place(aead::Aad::from([message as u8]), &mut sealed)
            .map_err(|_| AUTH)?;
        Ok(data.to_vec())
    }

    pub(super) fn expect(&mut self, message: Message, expected: &[u8]) -> Outcome<()> {
        if self.receive(message)? != expected {
            return Err(AUTH);
        }
        Ok(())
    }
}

#[test]
fn asymmetric_masks_are_prime_order_and_weak_shares_fail() {
    // Otherwise an honest share could itself leak password-dependent torsion.
    for mask in [Group25519::const_m(), Group25519::const_n()] {
        assert!(mask.is_torsion_free());
        assert!(!mask.is_small_order());
    }
    let pin = Password::new("012345");
    let mut message = [0; 33];
    message[0] = b'B';
    assert!(validate_share(&message, Role::Host, &pin).is_err());
    let torsion = Group25519::bytes_to_element(&message[1..]).unwrap();
    let mut check = |bytes: &[u8], valid| {
        message[1..].copy_from_slice(bytes);
        assert_eq!(validate_share(&message, Role::Host, &pin).is_ok(), valid);
    };
    let n = Group25519::const_n();
    check(n.compress().as_bytes(), true);
    check((n + torsion).compress().as_bytes(), false);
    check(
        (n * Group25519::hash_to_scalar(&pin)).compress().as_bytes(),
        false,
    );
    check(&[0xff; 32], false);
    assert!(validate_share(&message, Role::Laptop, &pin).is_err());
}
