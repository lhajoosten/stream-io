use std::{
    fs::File,
    io::{self, Read, Write},
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::{Mutex, mpsc},
    time::Instant,
};

use rustls::{CertificateError, Error as TlsError};
use subtle::ConstantTimeEq;
use tempfile::{Builder, NamedTempFile};

use crate::{
    replay_tests::{error, ragged_eof, tls_error, with_listener},
    transport::{self, Identities, Identity, Pin, TIMEOUT, Tls, reject},
};

const MAGIC: &[u8; 4] = b"SI01";
const RECORD_LEN: usize = 45;
const RECEIPT: &[u8] = b"fixture-approved\n";

#[derive(Clone, Copy)]
struct Record {
    generation: u64,
    enabled: bool,
    pin: Pin,
}

fn read_record(path: &Path) -> io::Result<Option<Record>> {
    let source = match File::open(path) {
        Ok(source) => source,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::with_capacity(RECORD_LEN + 1);
    source.take(RECORD_LEN as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() != RECORD_LEN || &bytes[..4] != MAGIC || bytes[12] > 1 {
        return Err(reject("invalid fixture policy"));
    }
    let generation = u64::from_be_bytes(bytes[4..12].try_into().unwrap());
    if generation == 0 {
        return Err(reject("invalid fixture policy"));
    }
    Ok(Some(Record {
        generation,
        enabled: bytes[12] != 0,
        pin: bytes[13..].try_into().unwrap(),
    }))
}

fn replace(staged: NamedTempFile, path: &Path) -> io::Result<()> {
    staged
        .persist(path)
        .map(|_| ())
        .map_err(|error| error.error)
}

fn commit(
    path: &Path,
    record: Record,
    install: impl FnOnce(NamedTempFile, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let save = || {
        let parent = path
            .parent()
            .ok_or_else(|| reject("expected a disposable policy directory"))?;
        let mut staged = Builder::new().prefix(".enrollment-").tempfile_in(parent)?;
        staged.write_all(MAGIC)?;
        staged.write_all(&record.generation.to_be_bytes())?;
        staged.write_all(&[u8::from(record.enabled)])?;
        staged.write_all(&record.pin)?;
        staged.as_file().sync_all()?;
        install(staged, path)
    };
    save().map_err(|_| io::Error::other("fixture policy was not committed"))
}

struct State {
    loaded: bool,
    fenced: bool,
    record: Option<Record>,
}

struct Policy {
    path: PathBuf,
    state: Mutex<State>,
}

impl Policy {
    fn load(path: PathBuf) -> Self {
        let record = read_record(&path);
        Self {
            path,
            state: Mutex::new(State {
                loaded: record.is_ok(),
                fenced: false,
                record: record.ok().flatten(),
            }),
        }
    }

    fn approve(&self, pin: Pin) -> io::Result<()> {
        let mut state = self.state.lock().unwrap();
        if !state.loaded
            || state.fenced
            || state
                .record
                .is_some_and(|record| record.enabled || bool::from(record.pin.ct_eq(&pin)))
        {
            return Err(reject("fixture enrollment not approved"));
        }
        let generation = state
            .record
            .map_or(0, |record| record.generation)
            .checked_add(1)
            .ok_or_else(|| reject("fixture generation exhausted"))?;
        let record = Record {
            generation,
            enabled: true,
            pin,
        };
        commit(&self.path, record, replace)?;
        state.record = Some(record);
        Ok(())
    }

    fn revoke(&self) -> io::Result<()> {
        self.revoke_using(replace)
    }

    fn revoke_using(
        &self,
        install: impl FnOnce(NamedTempFile, &Path) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut state = self.state.lock().unwrap();
        let record = state
            .record
            .as_mut()
            .filter(|record| record.enabled)
            .ok_or_else(|| reject("no active fixture enrollment"))?;
        record.enabled = false;
        let result = commit(&self.path, *record, install);
        state.fenced = result.is_err();
        result
    }

    fn admit(&self, pin: Pin) -> io::Result<u64> {
        self.state
            .lock()
            .unwrap()
            .record
            .filter(|record| record.enabled && bool::from(record.pin.ct_eq(&pin)))
            .map(|record| record.generation)
            .ok_or_else(|| reject("fixture peer is not approved"))
    }

    fn write(&self, generation: u64, send: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        let state = self.state.lock().unwrap();
        if state
            .record
            .is_some_and(|record| record.enabled && record.generation == generation)
        {
            send()
        } else {
            Err(reject("fixture session is no longer approved"))
        }
    }
}

fn send_receipt(policy: &Policy, tls: &mut Tls) -> io::Result<()> {
    policy.write(policy.admit(tls.peer_pin()?)?, || tls.send(RECEIPT))
}

fn read_receipt(tls: &mut Tls) -> io::Result<()> {
    let mut receipt = [0; RECEIPT.len()];
    let mut next = &mut receipt[..];
    let deadline = Instant::now() + TIMEOUT;
    while !next.is_empty() {
        let count = tls.read(next, deadline)?;
        if count == 0 {
            return Err(reject("unexpected EOF reading approved fixture receipt"));
        }
        next = &mut next[count..];
    }
    assert_eq!(receipt, RECEIPT);
    Ok(())
}

#[test]
fn test_missing_and_malformed_policy_deny_before_writes() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("policy");
    for bytes in [
        None,
        Some(b"".as_slice()),
        Some(b"invalid policy".as_slice()),
    ] {
        if let Some(bytes) = bytes {
            std::fs::write(&path, bytes).unwrap();
        }
        let policy = Policy::load(path.clone());
        error(policy.admit([0; 32]), "peer is not approved");
        error(
            policy.write(1, || panic!("unapproved write started")),
            "session is no longer approved",
        );
        if bytes.is_some() {
            error(policy.approve([0; 32]), "enrollment not approved");
        }
    }
}

#[test]
fn test_failed_replace_fences_locally_but_does_not_commit() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("policy");
    let policy = Policy::load(path.clone());
    let pin = [0; 32];
    policy.approve(pin).unwrap();
    let original = std::fs::read(&path).unwrap();
    let generation = policy.admit(pin).unwrap();

    error(
        policy.revoke_using(|staged, _| {
            assert!(staged.path().is_file());
            Err(io::Error::other("synthetic replace failure"))
        }),
        "fixture policy was not committed",
    );
    error(policy.admit(pin), "peer is not approved");
    error(
        policy.write(generation, || panic!("stale write started")),
        "session is no longer approved",
    );
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert_eq!(
        folder.path().read_dir().unwrap().count(),
        1,
        "staging file leaked"
    );
    assert_eq!(Policy::load(path).admit(pin).unwrap(), generation);
}

#[test]
fn test_tls_rejects_wrong_role_and_expected_host_address() {
    let folder = tempfile::tempdir().unwrap();
    let policy = Policy::load(folder.path().join("policy"));
    let ids = Identities::generate().unwrap();
    let server = transport::server_config(ids.root.clone(), &ids.host).unwrap();

    policy.approve(ids.host.pin()).unwrap();
    let (host, client) = with_listener(
        |listener| {
            send_receipt(
                &policy,
                &mut transport::accept_for_policy(listener, server.clone())?,
            )
        },
        |port| {
            let config = transport::client_config(ids.root.clone(), Some(&ids.host))?;
            transport::connect(port, config, &ids.host.pin())
                .and_then(|mut tls| ragged_eof(&mut tls))
        },
    );
    if let Err(error) = client {
        assert!(
            matches!(tls_error(&error), Some(TlsError::AlertReceived(_))),
            "{error:?}"
        );
    }
    assert!(matches!(
        tls_error(&host.unwrap_err()),
        Some(TlsError::InvalidCertificate(
            CertificateError::InvalidPurpose | CertificateError::InvalidPurposeContext { .. }
        ))
    ));

    policy.revoke().unwrap();
    policy.approve(ids.laptop.pin()).unwrap();
    let (host, client) = with_listener(
        |listener| {
            send_receipt(
                &policy,
                &mut transport::accept_for_policy(listener, server)?,
            )
        },
        |port| {
            let config = transport::client_config(ids.root.clone(), Some(&ids.laptop))?;
            transport::connect_expect(port, config, &ids.host.pin(), Ipv4Addr::new(127, 0, 0, 2))
                .map(|_| ())
        },
    );
    assert!(matches!(
        tls_error(&client.unwrap_err()),
        Some(TlsError::InvalidCertificate(
            CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. }
        ))
    ));
    let host_error = host.unwrap_err();
    assert!(
        matches!(tls_error(&host_error), Some(TlsError::AlertReceived(_))),
        "host error: {host_error:?}"
    );
}

#[test]
fn test_revoke_held_session_reopen_and_rotate_over_loopback() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("policy");
    let policy = Policy::load(path.clone());
    let ids = Identities::generate().unwrap();
    let server = transport::server_config(ids.root.clone(), &ids.host).unwrap();
    let connect = |current: &Policy, identity: &Identity, allowed: bool| {
        let (host, client) = with_listener(
            |listener| {
                send_receipt(
                    current,
                    &mut transport::accept_for_policy(listener, server.clone())?,
                )
            },
            |port| {
                let config = transport::client_config(ids.root.clone(), Some(identity))?;
                let mut tls = transport::connect(port, config, &ids.host.pin())?;
                if allowed {
                    read_receipt(&mut tls)
                } else {
                    ragged_eof(&mut tls)
                }
            },
        );
        client.unwrap();
        if allowed {
            host.unwrap();
        } else {
            error(host, "peer is not approved");
        }
    };

    connect(&policy, &ids.laptop, false);
    policy.approve(ids.laptop.pin()).unwrap();
    connect(&policy, &ids.alternate, false);

    let (fenced, released) = mpsc::sync_channel(1);
    let current = &policy;
    let config = server.clone();
    let (host, client) = with_listener(
        move |listener| -> io::Result<()> {
            let mut tls = transport::accept_for_policy(listener, config)?;
            let generation = current.admit(tls.peer_pin()?)?;
            current.write(generation, || tls.send(RECEIPT))?;
            released
                .recv_timeout(TIMEOUT)
                .expect("revocation did not complete");
            error(
                current.write(generation, || panic!("stale socket write started")),
                "session is no longer approved",
            );
            Ok(())
        },
        |port| {
            let config = transport::client_config(ids.root.clone(), Some(&ids.laptop))?;
            let mut tls = transport::connect(port, config, &ids.host.pin())?;
            read_receipt(&mut tls)?;
            policy.revoke()?;
            fenced.send(()).unwrap();
            ragged_eof(&mut tls)
        },
    );
    host.unwrap();
    client.unwrap();

    connect(&policy, &ids.laptop, false);
    let reloaded = Policy::load(path);
    connect(&reloaded, &ids.laptop, false);
    error(
        reloaded.approve(ids.laptop.pin()),
        "enrollment not approved",
    );
    reloaded.approve(ids.alternate.pin()).unwrap();
    connect(&reloaded, &ids.alternate, true);
    connect(&reloaded, &ids.laptop, false);
}
