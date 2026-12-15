//! The real Bluetooth under the phone feature (row F-NET-37): an RFCOMM stream socket (`AF_BLUETOOTH`, `BTPROTO_RFCOMM`, raw `libc` calls, no
//! library) and [`RealTransport`], which opens the service-lookup channel (L2CAP PSM 1, through [`crate::bthid_sys::L2Sock`]) and RFCOMM channels to
//! a paired phone. Linux only; on any other system every open answers in one sentence. Needs the same rights as the other Bluetooth sockets, and
//! a phone that is paired (the kernel holds the link key: the socket asks for an encrypted, authenticated link).
//!
//! Nothing here is unit-tested with a socket (a test needs a phone): the sentences are ([`crate::btchan::connect_words`]), the protocol above it
//! is (the fake transport), and the diagnostic `iyakki dev phone probe` is how a person checks it with a real phone.
//!
//! To remove: delete this file, its line in `lib.rs`.
// SPDX-License-Identifier: Apache-2.0

use crate::btchan::{BtTransport, Chan};

/// The real transport (Linux sockets).
pub struct RealTransport;

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crate::bthid::{Channel, Recv};
    use crate::bthid_sys::{poll_one, L2Sock};
    use crate::btchan::connect_words;
    use crate::btmgmt;
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
    use std::time::Duration;

    const AF_BLUETOOTH: i32 = 31;
    const BTPROTO_RFCOMM: i32 = 3;
    const SOL_BLUETOOTH: i32 = 274;
    const BT_SECURITY: i32 = 4;
    const BT_SECURITY_MEDIUM: u8 = 2;
    const CONNECT_SECS: u64 = 12;
    const PSM_SDP: u16 = 0x0001;
    const WORDS_WHAT: &str = "message, contact or call access";

    /// `struct sockaddr_rc`: family, address (kernel byte order), channel, one byte of padding (the kernel wants at least 10 bytes).
    pub(super) fn sockaddr_rc(addr: [u8; 6], channel: u8) -> [u8; 10] {
        let mut s = [0u8; 10];
        s[0..2].copy_from_slice(&(AF_BLUETOOTH as u16).to_le_bytes());
        s[2..8].copy_from_slice(&addr);
        s[8] = channel;
        s
    }

    pub struct RfcommSock {
        fd: OwnedFd,
    }

    impl RfcommSock {
        /// Connects to channel `channel` of the paired phone `addr` (kernel byte order). The error is the errno.
        pub fn connect(addr: [u8; 6], channel: u8, secs: u64) -> Result<RfcommSock, i32> {
            // SAFETY: plain socket call; the descriptor is owned right away
            let fd = unsafe { libc::socket(AF_BLUETOOTH, libc::SOCK_STREAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK, BTPROTO_RFCOMM) };
            if fd < 0 {
                return Err(io::Error::last_os_error().raw_os_error().unwrap_or(libc::ENODEV));
            }
            // SAFETY: fd is fresh and ours
            let fd = unsafe { OwnedFd::from_raw_fd(fd) };
            // struct bt_security { level, key_size }: an encrypted and authenticated link, which a paired phone passes
            let sec = [BT_SECURITY_MEDIUM, 0u8];
            // SAFETY: valid pointer and length for the option value
            unsafe { libc::setsockopt(fd.as_raw_fd(), SOL_BLUETOOTH, BT_SECURITY, sec.as_ptr() as *const libc::c_void, sec.len() as u32) };
            let sa = sockaddr_rc(addr, channel);
            // SAFETY: sa is 10 readable bytes and the length says so
            let r = unsafe { libc::connect(fd.as_raw_fd(), sa.as_ptr() as *const libc::sockaddr, sa.len() as u32) };
            if r < 0 {
                let e = io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO);
                if e != libc::EINPROGRESS {
                    return Err(e);
                }
            }
            if poll_one(fd.as_raw_fd(), libc::POLLOUT, (secs * 1000) as i32) == 0 {
                return Err(libc::ETIMEDOUT);
            }
            let mut err: libc::c_int = 0;
            let mut len = std::mem::size_of::<libc::c_int>() as u32;
            // SAFETY: valid pointers for SO_ERROR
            unsafe { libc::getsockopt(fd.as_raw_fd(), libc::SOL_SOCKET, libc::SO_ERROR, &mut err as *mut _ as *mut libc::c_void, &mut len) };
            if err != 0 {
                return Err(err);
            }
            Ok(RfcommSock { fd })
        }

        fn raw(&self) -> RawFd {
            self.fd.as_raw_fd()
        }
    }

    impl Channel for RfcommSock {
        fn send(&mut self, data: &[u8]) -> io::Result<()> {
            let mut off = 0;
            while off < data.len() {
                // SAFETY: the slice is valid for its length
                let n = unsafe { libc::write(self.raw(), data[off..].as_ptr() as *const libc::c_void, data.len() - off) };
                if n >= 0 {
                    off += n as usize;
                    continue;
                }
                let e = io::Error::last_os_error();
                if e.kind() != io::ErrorKind::WouldBlock {
                    return Err(e);
                }
                if poll_one(self.raw(), libc::POLLOUT, 5000) == 0 {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "the phone does not take data"));
                }
            }
            Ok(())
        }

        fn recv(&mut self, wait: Duration) -> io::Result<Recv> {
            let rev = poll_one(self.raw(), libc::POLLIN | libc::POLLHUP | libc::POLLERR, wait.as_millis().min(i32::MAX as u128) as i32);
            if rev == 0 {
                return Ok(Recv::Timeout);
            }
            let mut buf = vec![0u8; 4096];
            // SAFETY: buf is valid for its length
            let n = unsafe { libc::read(self.raw(), buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
            if n < 0 {
                let e = io::Error::last_os_error();
                return if e.kind() == io::ErrorKind::WouldBlock { Ok(Recv::Timeout) } else { Ok(Recv::Closed) };
            }
            if n == 0 {
                return Ok(Recv::Closed);
            }
            buf.truncate(n as usize);
            Ok(Recv::Data(buf))
        }
    }

    impl BtTransport for RealTransport {
        fn open_sdp(&self, addr: &str) -> Result<Chan, String> {
            let a = btmgmt::parse_addr(addr).ok_or_else(|| format!("{addr} is not a Bluetooth address"))?;
            match L2Sock::connect(a, PSM_SDP, CONNECT_SECS) {
                Ok(s) => Ok(Box::new(s)),
                Err(crate::bthid::HidError::Connect(e)) => Err(connect_words(e, WORDS_WHAT)),
                Err(_) => Err(connect_words(0, WORDS_WHAT)),
            }
        }

        fn open_rfcomm(&self, addr: &str, channel: u8) -> Result<Chan, String> {
            let a = btmgmt::parse_addr(addr).ok_or_else(|| format!("{addr} is not a Bluetooth address"))?;
            if !(1..=30).contains(&channel) {
                return Err(format!("{channel} is not an RFCOMM channel"));
            }
            RfcommSock::connect(a, channel, CONNECT_SECS).map(|s| Box::new(s) as Chan).map_err(|e| connect_words(e, WORDS_WHAT))
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_socket_address_is_the_kernels_rfcomm_layout() {
            // family 31 little endian, six address bytes, the channel, one byte of padding: ten bytes
            assert_eq!(sockaddr_rc([1, 2, 3, 4, 5, 6], 13), [31, 0, 1, 2, 3, 4, 5, 6, 13, 0]);
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::RfcommSock;

#[cfg(not(target_os = "linux"))]
impl BtTransport for RealTransport {
    fn open_sdp(&self, _: &str) -> Result<Chan, String> {
        Err("Bluetooth channels to a phone need Linux".into())
    }
    fn open_rfcomm(&self, _: &str, _: u8) -> Result<Chan, String> {
        Err("Bluetooth channels to a phone need Linux".into())
    }
}
