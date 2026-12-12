//! Every read and write, including a partial frame, shares the original
//! invitation deadline. Poll nonblocking sockets so cancellation also works
//! during a stalled Winsock receive, without retrying a timed-out socket.
use super::{CANCELLED, DISCONNECTED, EXPIRED, Outcome};
use std::{
    io::{self, ErrorKind, Read, Write},
    net::{Shutdown, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

pub(super) struct Wire<'a> {
    socket: TcpStream,
    deadline: Instant,
    cancel: &'a AtomicBool,
}

impl<'a> Wire<'a> {
    pub(super) fn new(
        socket: TcpStream,
        deadline: Instant,
        cancel: &'a AtomicBool,
    ) -> Outcome<Self> {
        socket.set_nonblocking(true).map_err(|_| DISCONNECTED)?;
        Ok(Self {
            socket,
            deadline,
            cancel,
        })
    }

    pub(super) fn check(&self) -> Outcome<()> {
        if self.cancel.load(Ordering::Acquire) {
            return Err(CANCELLED);
        }
        if Instant::now() >= self.deadline {
            return Err(EXPIRED);
        }
        Ok(())
    }

    fn poll(&self, mut operation: impl FnMut(&TcpStream) -> io::Result<usize>) -> Outcome<usize> {
        loop {
            self.check()?;
            match operation(&self.socket) {
                Ok(n) => return Ok(n),
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return Err(DISCONNECTED),
            }
        }
    }

    pub(super) fn send(&self, mut bytes: &[u8]) -> Outcome<()> {
        while !bytes.is_empty() {
            let n = self.poll(|mut s| s.write(bytes))?;
            if n == 0 {
                return Err(DISCONNECTED);
            }
            bytes = &bytes[n..];
        }
        Ok(())
    }

    pub(super) fn receive(&self, mut bytes: &mut [u8]) -> Outcome<()> {
        while !bytes.is_empty() {
            let n = self.poll(|mut s| s.read(bytes))?;
            if n == 0 {
                return Err(DISCONNECTED);
            }
            bytes = &mut bytes[n..];
        }
        Ok(())
    }

    pub(super) fn finish_writing(&self) -> Outcome<()> {
        self.socket
            .shutdown(Shutdown::Write)
            .map_err(|_| DISCONNECTED)
    }

    pub(super) fn expect_eof(&self) -> Outcome<()> {
        match self.poll(|mut s| s.read(&mut [0]))? {
            0 => Ok(()),
            _ => Err(DISCONNECTED),
        }
    }
}
