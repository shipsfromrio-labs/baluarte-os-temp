//! The system calls that the standard library lacks, each behind a safe function.

use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr;

/// More than the kernel lets anybody send at once with its usual settings.
const LONGEST: usize = 256 * 1024;
/// A command has three streams at most.
const MOST_DESCRIPTORS: usize = 3;

pub fn check(result: libc::c_long) -> io::Result<libc::c_long> {
    if result < 0 { Err(io::Error::last_os_error()) } else { Ok(result) }
}

/// Connects to a socket that keeps messages apart.
pub fn connect(path: &Path) -> io::Result<OwnedFd> {
    let name = path.as_os_str().as_bytes();
    // SAFETY: zero is valid for a structure of integers, it outlives the call, and the descriptor is new.
    unsafe {
        let kind = libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC;
        let socket = OwnedFd::from_raw_fd(check(libc::socket(libc::AF_UNIX, kind, 0).into())? as RawFd);
        let mut address: libc::sockaddr_un = std::mem::zeroed();
        address.sun_family = libc::AF_UNIX as libc::sa_family_t;
        if name.len() >= address.sun_path.len() {
            return Err(io::Error::other("the name is too long"));
        }
        for (to, from) in address.sun_path.iter_mut().zip(name) {
            *to = *from as libc::c_char;
        }
        let length = size_of_val(&address) as libc::socklen_t;
        check(libc::connect(socket.as_raw_fd(), (&raw const address).cast(), length).into())?;
        Ok(socket)
    }
}

pub fn accept(listener: &OwnedFd) -> io::Result<OwnedFd> {
    // SAFETY: nobody asks for the address of the other end, and the descriptor is new.
    unsafe {
        let socket = libc::accept4(listener.as_raw_fd(), ptr::null_mut(), ptr::null_mut(), libc::SOCK_CLOEXEC);
        Ok(OwnedFd::from_raw_fd(check(socket.into())? as RawFd))
    }
}

/// Room for `MOST_DESCRIPTORS`, aligned as the kernel wants.
type Control = [u64; 8];

pub fn send(socket: &OwnedFd, text: &[u8], descriptors: &[OwnedFd]) -> io::Result<()> {
    let mut control: Control = [0; 8];
    let raw: Vec<RawFd> = descriptors.iter().take(MOST_DESCRIPTORS).map(AsRawFd::as_raw_fd).collect();
    let size = size_of_val(raw.as_slice()) as libc::c_uint;
    let mut part = libc::iovec { iov_base: text.as_ptr().cast_mut().cast(), iov_len: text.len() };
    // SAFETY: the header points at buffers that outlive the call, and CMSG_* stay inside `control`, which has room for
    // as many descriptors as `raw` can hold.
    unsafe {
        let mut message: libc::msghdr = std::mem::zeroed();
        message.msg_iov = &raw mut part;
        message.msg_iovlen = 1;
        if !raw.is_empty() {
            message.msg_control = control.as_mut_ptr().cast();
            message.msg_controllen = libc::CMSG_SPACE(size) as _;
            let header = libc::CMSG_FIRSTHDR(&raw const message);
            (*header).cmsg_level = libc::SOL_SOCKET;
            (*header).cmsg_type = libc::SCM_RIGHTS;
            (*header).cmsg_len = libc::CMSG_LEN(size) as _;
            ptr::copy_nonoverlapping(raw.as_ptr().cast::<u8>(), libc::CMSG_DATA(header), size as usize);
        }
        check(libc::sendmsg(socket.as_raw_fd(), &raw const message, libc::MSG_NOSIGNAL) as libc::c_long)?;
    }
    Ok(())
}

/// Waits for the next message and the descriptors in it. `None` once the other end is closed.
pub fn receive(socket: &OwnedFd) -> io::Result<Option<(Vec<u8>, Vec<OwnedFd>)>> {
    let mut control: Control = [0; 8];
    let mut text = vec![0; LONGEST];
    let mut part = libc::iovec { iov_base: text.as_mut_ptr().cast(), iov_len: text.len() };
    let mut descriptors = Vec::new();
    // SAFETY: the header points at buffers that outlive the call; the kernel says how much of `control` it filled, and
    // CMSG_* walk only that part. Each descriptor in it is new and ours.
    let (length, cut) = unsafe {
        let mut message: libc::msghdr = std::mem::zeroed();
        message.msg_iov = &raw mut part;
        message.msg_iovlen = 1;
        message.msg_control = control.as_mut_ptr().cast();
        message.msg_controllen = size_of_val(&control) as _;
        let flags = libc::MSG_CMSG_CLOEXEC;
        let length = check(libc::recvmsg(socket.as_raw_fd(), &raw mut message, flags) as libc::c_long)?;
        let mut header = libc::CMSG_FIRSTHDR(&raw const message);
        while !header.is_null() {
            if (*header).cmsg_level == libc::SOL_SOCKET && (*header).cmsg_type == libc::SCM_RIGHTS {
                let whole: usize = (*header).cmsg_len as _;
                let first = libc::CMSG_DATA(header).cast::<RawFd>();
                for number in 0..(whole - libc::CMSG_LEN(0) as usize) / size_of::<RawFd>() {
                    descriptors.push(OwnedFd::from_raw_fd(first.add(number).read_unaligned()));
                }
            }
            header = libc::CMSG_NXTHDR(&raw const message, header);
        }
        (length as usize, message.msg_flags & (libc::MSG_TRUNC | libc::MSG_CTRUNC) != 0)
    };
    if cut {
        return Err(io::Error::other("the message is too long"));
    }
    text.truncate(length);
    Ok((length > 0).then_some((text, descriptors)))
}

/// Waits until one of `entries` has something to say, for at most `limit` milliseconds, or for ever if it is negative.
/// Returns how many have.
pub fn wait(entries: &mut [libc::pollfd], limit: libc::c_int) -> io::Result<usize> {
    loop {
        // SAFETY: `entries` outlives the call, and its length is right.
        let ready = unsafe { libc::poll(entries.as_mut_ptr(), entries.len() as libc::nfds_t, limit) };
        match check(ready.into()) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            other => return other.map(|ready| ready as usize),
        }
    }
}

fn set_of(signals: &[libc::c_int]) -> libc::sigset_t {
    // SAFETY: zero is valid for a set of signals, and both calls only write to it.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&raw mut set);
        for signal in signals {
            libc::sigaddset(&raw mut set, *signal);
        }
        set
    }
}

/// From now on these signals do nothing by themselves, and can be read from the file.
pub fn signals(signals: &[libc::c_int]) -> io::Result<File> {
    let set = set_of(signals);
    // SAFETY: `set` outlives both calls, and the descriptor is new.
    unsafe {
        check(libc::sigprocmask(libc::SIG_BLOCK, &raw const set, ptr::null_mut()).into())?;
        let descriptor = check(libc::signalfd(-1, &raw const set, libc::SFD_CLOEXEC).into())?;
        Ok(File::from_raw_fd(descriptor as RawFd))
    }
}

pub fn next_signal(mut signals: &File) -> io::Result<libc::c_int> {
    let mut record = [0; size_of::<libc::signalfd_siginfo>()];
    signals.read_exact(&mut record)?;
    // The number of the signal comes first.
    Ok(i32::from_ne_bytes([record[0], record[1], record[2], record[3]]))
}

/// Runs in a new process before its program does: it gets a session of its own, with its input as the terminal if that
/// is one, and hears every signal.
pub fn lead(terminal: bool) -> io::Result<()> {
    let none = set_of(&[]);
    // SAFETY: calls with plain integers, and a set that outlives its call.
    unsafe {
        check(libc::sigprocmask(libc::SIG_SETMASK, &raw const none, ptr::null_mut()).into())?;
        check(libc::setsid().into())?;
        if terminal {
            check(libc::ioctl(0, libc::TIOCSCTTY, 0).into())?;
        }
    }
    Ok(())
}

pub fn close_on_exec(descriptor: &OwnedFd) -> io::Result<()> {
    // SAFETY: a call with plain integers.
    check(unsafe { libc::fcntl(descriptor.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) }.into()).map(drop)
}

/// A new terminal: the end for whoever watches it, and the end for programs.
pub fn terminal() -> io::Result<(OwnedFd, OwnedFd)> {
    let (mut ours, mut theirs) = (-1, -1);
    let none = ptr::null_mut();
    // SAFETY: the call writes two descriptors, which are then ours alone, and the rest may be left out.
    let ends = unsafe {
        check(libc::openpty(&raw mut ours, &raw mut theirs, none, ptr::null_mut(), ptr::null_mut()).into())?;
        (OwnedFd::from_raw_fd(ours), OwnedFd::from_raw_fd(theirs))
    };
    close_on_exec(&ends.0)?;
    close_on_exec(&ends.1)?;
    Ok(ends)
}

/// Gives one terminal the size of another.
pub fn copy_size(from: &impl AsFd, to: &impl AsFd) {
    // SAFETY: zero is valid for four integers, which outlive both calls.
    unsafe {
        let mut size: libc::winsize = std::mem::zeroed();
        if libc::ioctl(from.as_fd().as_raw_fd(), libc::TIOCGWINSZ, &raw mut size) == 0 {
            libc::ioctl(to.as_fd().as_raw_fd(), libc::TIOCSWINSZ, &raw const size);
        }
    }
}

/// From now on the terminal hands over every key as it is. Returns what brings it back.
pub fn every_key(terminal: &impl AsFd) -> io::Result<libc::termios> {
    let descriptor = terminal.as_fd().as_raw_fd();
    // SAFETY: zero is valid for a structure of integers, which outlives the calls.
    unsafe {
        let mut before: libc::termios = std::mem::zeroed();
        check(libc::tcgetattr(descriptor, &raw mut before).into())?;
        let mut raw = before;
        libc::cfmakeraw(&raw mut raw);
        check(libc::tcsetattr(descriptor, libc::TCSADRAIN, &raw const raw).into())?;
        Ok(before)
    }
}

pub fn restore(terminal: &impl AsFd, before: &libc::termios) {
    // SAFETY: `before` outlives the call. If it fails, there is nothing left to do.
    unsafe { libc::tcsetattr(terminal.as_fd().as_raw_fd(), libc::TCSADRAIN, before) };
}

/// Sends a signal to a group of processes, or with 1 to every process that there is but this one. They may be gone.
pub fn signal_group(group: i32, signal: libc::c_int) {
    // SAFETY: a call with plain integers.
    unsafe { libc::kill(-group, signal) };
}

pub enum Ended {
    /// The process with this number, and the code that a shell would give it.
    One(i32, u8),
    /// None by now, but others still run.
    NotYet,
    Nobody,
}

/// Asks for a child that has ended. The first process of a box gets everybody whose parent ended as its own.
pub fn ended() -> Ended {
    let mut status = 0;
    // SAFETY: `status` outlives the call.
    match unsafe { libc::waitpid(-1, &raw mut status, libc::WNOHANG) } {
        0 => Ended::NotYet,
        pid if pid > 0 => {
            let signal = libc::WIFSIGNALED(status);
            let code = if signal { 128 + libc::WTERMSIG(status) } else { libc::WEXITSTATUS(status) };
            Ended::One(pid, code as u8)
        }
        _ => Ended::Nobody,
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::os::unix::net::UnixDatagram;

    use super::*;

    #[test]
    fn a_message_brings_its_descriptors_along() {
        let (ours, theirs) = UnixDatagram::pair().unwrap();
        let (ours, theirs) = (OwnedFd::from(ours), OwnedFd::from(theirs));
        let pipes: Vec<_> = (0..MOST_DESCRIPTORS).map(|_| io::pipe().unwrap()).collect();
        let (readers, writers): (Vec<_>, Vec<_>) = pipes.into_iter().unzip();
        let writers: Vec<OwnedFd> = writers.into_iter().map(OwnedFd::from).collect();
        send(&theirs, b"three", &writers).unwrap();
        drop(writers);

        let (text, received) = receive(&ours).unwrap().unwrap();
        assert_eq!(text, b"three");
        assert_eq!(received.len(), MOST_DESCRIPTORS);
        for (number, (writer, mut reader)) in received.into_iter().zip(readers).enumerate() {
            File::from(writer).write_all(&[number as u8]).unwrap();
            let mut all = Vec::new();
            reader.read_to_end(&mut all).unwrap();
            assert_eq!(all, [number as u8]);
        }
    }

    #[test]
    fn a_new_terminal_takes_the_size_of_another() {
        let ((first, _one), (second, two)) = (terminal().unwrap(), terminal().unwrap());
        let wanted = libc::winsize { ws_row: 7, ws_col: 9, ws_xpixel: 0, ws_ypixel: 0 };
        // SAFETY: the structure outlives the call, which only reads it.
        assert_eq!(unsafe { libc::ioctl(first.as_raw_fd(), libc::TIOCSWINSZ, &raw const wanted) }, 0);
        copy_size(&first, &second);
        // SAFETY: zero is valid for four integers, which outlive the call.
        let size = unsafe {
            let mut size: libc::winsize = std::mem::zeroed();
            libc::ioctl(two.as_raw_fd(), libc::TIOCGWINSZ, &raw mut size);
            size
        };
        assert_eq!((size.ws_row, size.ws_col), (7, 9));
    }
}
