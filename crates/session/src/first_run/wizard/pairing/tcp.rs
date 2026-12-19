//! One nonblocking IPv4 dial for either rendezvous method. No probe or
//! fallback. The socket moves into the existing nonblocking code protocol.
use super::{Step, invitation::connect_once};
use std::{
    io,
    net::{Ipv4Addr, SocketAddrV4, TcpStream},
    os::windows::io::{AsRawSocket, FromRawSocket},
    ptr,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};
use windows_sys::Win32::Networking::WinSock::*;

const STARTUP: &str = "Could not start Windows networking. Restart Stream I/O and check that the network is available.";
const REFUSED: &str = "Found the gaming PC, but TCP 49018 was refused. Check that the PC still shows Ready with the same address. Cancel on both and show a fresh code. A test connection can use up the invitation.";
const DENIED: &str = "Windows denied the laptop’s connection on TCP 49018. Check the laptop’s network policy on your private network for stream-io-setup-window.exe (installed or private kit) or stream-io-first-run.exe (standalone). Keep the firewall on.";
pub(super) const ROUTE: &str = "Found a PC invitation, but there is no usable route on the selected network. Choose addresses on the same private subnet on both devices. Avoid guest Wi-Fi and check VPN routing.";
const FAILED: &str = "Found the gaming PC, but could not connect on TCP 49018. Check that the PC still shows Ready and both addresses are on the same private network. Keep the firewall on.";

fn explain(error: io::Error) -> &'static str {
    match error.raw_os_error() {
        Some(WSAETIMEDOUT) => super::invitation::TIMEOUT,
        Some(WSAECONNREFUSED) => REFUSED,
        Some(WSAEACCES) => DENIED,
        Some(WSAEADDRNOTAVAIL | WSAENETDOWN | WSAENETUNREACH | WSAEHOSTDOWN | WSAEHOSTUNREACH) => {
            ROUTE
        }
        _ => FAILED,
    }
}

fn last_error() -> i32 {
    // SAFETY: read the calling thread's error immediately after a failed Winsock call.
    unsafe { WSAGetLastError() }
}

// Bluetooth discovery need not have used std::net before this dial. Hold
// our own Winsock reference until after the worker has dropped its stream.
pub(super) struct Winsock(());

pub(super) struct DialSource {
    pub ip: Ipv4Addr,
    pub index: u32,
}

impl Winsock {
    pub(super) fn start() -> Step<Self> {
        let mut data = std::mem::MaybeUninit::<WSADATA>::uninit();
        // SAFETY: live, aligned writable storage for the synchronous output.
        if unsafe { WSAStartup(0x0202, data.as_mut_ptr()) } != 0 {
            return Err(STARTUP);
        }
        let guard = Self(());
        // SAFETY: successful startup initialized the negotiated version.
        if unsafe { (*data.as_ptr()).wVersion } != 0x0202 {
            return Err(STARTUP);
        }
        Ok(guard)
    }

    pub(super) fn dial(
        &self,
        source: DialSource,
        destination: SocketAddrV4,
        deadline: Instant,
        cancel: &AtomicBool,
    ) -> Step<TcpStream> {
        // SAFETY: initialized Winsock, no protocol-info or group pointer,
        // new non-inheritable socket with the flags required by std::net.
        let raw = unsafe {
            WSASocketW(
                AF_INET.into(),
                SOCK_STREAM,
                IPPROTO_TCP,
                ptr::null(),
                0,
                WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT,
            )
        };
        if raw == INVALID_SOCKET {
            return Err(explain(io::Error::from_raw_os_error(last_error())));
        }
        // SAFETY: sole ownership of a valid socket transfers exactly once.
        // All early returns drop it, including an in-flight connection.
        let stream = unsafe { TcpStream::from_raw_socket(raw as _) };
        stream.set_nonblocking(true).map_err(explain)?;
        let local = address(source.ip, 0);
        let interface = source.index.to_be_bytes();
        // SAFETY: stream owns raw. Synchronous calls borrow correctly sized
        // live inputs. IP_UNICAST_IF uses a network-order IPv4 interface index.
        if unsafe {
            setsockopt(raw, IPPROTO_IP, IP_UNICAST_IF, interface.as_ptr(), 4) != 0
                || bind(raw, ptr::from_ref(&local).cast(), ADDRESS_SIZE) != 0
        } {
            return Err(explain(io::Error::from_raw_os_error(last_error())));
        }
        let remote = address(*destination.ip(), destination.port());
        connect_once(
            deadline,
            cancel,
            || {
                // SAFETY: stream owns raw through completion. Winsock copies the
                // initialized IPv4 address before this nonblocking call returns.
                if unsafe { connect(raw, ptr::from_ref(&remote).cast(), ADDRESS_SIZE) } == 0 {
                    return Ok(true);
                }
                match last_error() {
                    WSAEWOULDBLOCK => Ok(false),
                    code => Err(explain(io::Error::from_raw_os_error(code))),
                }
            },
            |wait| completed(&stream, wait),
        )?;
        Ok(stream)
    }
}

impl Drop for Winsock {
    fn drop(&mut self) {
        // SAFETY: each guard balances precisely one successful WSAStartup.
        unsafe { WSACleanup() };
    }
}

const ADDRESS_SIZE: i32 = size_of::<SOCKADDR_IN>() as i32;
fn address(ip: Ipv4Addr, port: u16) -> SOCKADDR_IN {
    SOCKADDR_IN {
        sin_family: AF_INET,
        sin_port: port.to_be(),
        sin_addr: IN_ADDR {
            S_un: IN_ADDR_0 {
                S_addr: u32::from_ne_bytes(ip.octets()),
            },
        },
        sin_zero: [0; 8],
    }
}

fn completed(stream: &TcpStream, wait: Duration) -> Step<bool> {
    let mut writable = FD_SET {
        fd_count: 1,
        fd_array: [0; FD_SETSIZE as usize],
    };
    writable.fd_array[0] = stream.as_raw_socket() as SOCKET;
    let mut failed = writable;
    let timeout = TIMEVAL {
        tv_sec: 0,
        tv_usec: wait.subsec_micros() as i32,
    };
    // SAFETY: the two disjoint sets each contain one borrowed live socket.
    // select updates both synchronously and never retains these pointers.
    match unsafe { select(0, ptr::null_mut(), &mut writable, &mut failed, &timeout) } {
        SOCKET_ERROR => Err(explain(io::Error::from_raw_os_error(last_error()))),
        0 => Ok(false),
        _ => {
            // Winsock reports failed connects through exceptfds. Do not
            // mistake readiness alone for acceptance by the other device.
            if let Some(error) = stream.take_error().map_err(explain)? {
                return Err(explain(error));
            }
            if failed.fd_count != 0 || writable.fd_count != 1 {
                return Err(FAILED);
            }
            Ok(true)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{SocketAddr, TcpListener};
    use windows_sys::Win32::NetworkManagement::IpHelper::GetBestInterface;

    #[test]
    fn connection_failure_advice_identifies_the_applicable_program() {
        assert_eq!(
            explain(io::Error::from_raw_os_error(WSAETIMEDOUT)),
            "Found the gaming PC, but TCP 49018 timed out. If the code is still open, check the PC’s Private inbound rule on TCP 49018 for stream-io-setup-window.exe (installed or private kit) or stream-io-first-run.exe (standalone), and check for guest Wi-Fi or client isolation. Keep the firewall on."
        );
        assert_eq!(
            explain(io::Error::from_raw_os_error(WSAEACCES)),
            "Windows denied the laptop’s connection on TCP 49018. Check the laptop’s network policy on your private network for stream-io-setup-window.exe (installed or private kit) or stream-io-first-run.exe (standalone). Keep the firewall on."
        );
        assert_eq!(
            explain(io::Error::from_raw_os_error(WSAECONNREFUSED)),
            "Found the gaming PC, but TCP 49018 was refused. Check that the PC still shows Ready with the same address. Cancel on both and show a fresh code. A test connection can use up the invitation."
        );
    }

    #[test]
    fn only_known_winsock_causes_receive_specific_guidance() {
        for (code, expected) in [
            (WSAETIMEDOUT, super::super::invitation::TIMEOUT),
            (WSAECONNREFUSED, REFUSED),
            (WSAEACCES, DENIED),
            (WSAENETUNREACH, ROUTE),
            (WSAEHOSTUNREACH, ROUTE),
            (WSAEADDRNOTAVAIL, ROUTE),
            (WSAECONNRESET, FAILED),
        ] {
            assert_eq!(explain(io::Error::from_raw_os_error(code)), expected);
        }
    }

    #[test]
    fn loopback_dial_binds_source_once_and_cancellation_does_not_connect() {
        let winsock = Winsock::start().unwrap();
        let ip = Ipv4Addr::LOCALHOST;
        let mut index = 0;
        // SAFETY: local route lookup for loopback only, live output DWORD.
        assert_eq!(
            unsafe { GetBestInterface(u32::from_ne_bytes(ip.octets()), &mut index) },
            0
        );
        let listener = TcpListener::bind((ip, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let SocketAddr::V4(address) = listener.local_addr().unwrap() else {
            panic!()
        };
        let end = Instant::now() + Duration::from_secs(5);
        let dial = |cancelled| {
            winsock.dial(
                DialSource { ip, index },
                address,
                end,
                &AtomicBool::new(cancelled),
            )
        };
        assert_eq!(dial(true).unwrap_err(), super::super::EXPIRED);
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        let client = dial(false).unwrap();
        let (_, source) = listener.accept().unwrap();
        assert_eq!(client.local_addr().unwrap(), source);
        assert_eq!(source.ip(), ip);
        assert_eq!(client.peer_addr().unwrap(), SocketAddr::V4(address));
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
    }
}
