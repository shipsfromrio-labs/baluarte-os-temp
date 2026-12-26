//! The system calls the standard library lacks, each behind a safe function.

use std::ffi::{CStr, CString};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

pub fn check(result: libc::c_long) -> io::Result<libc::c_long> {
    if result < 0 { Err(io::Error::last_os_error()) } else { Ok(result) }
}

pub fn c_path(path: &Path) -> CString {
    CString::new(path.as_os_str().as_bytes()).expect("a path from the system or from TOML has no zero byte")
}

/// Starts a copy of this process with the given namespaces, already inside `cgroup`, and returns its id
/// twice: once for the parent, and `None` in the child.
///
/// # Safety
/// The caller must have a single thread, since only the calling one exists in the child.
pub unsafe fn fork_into(namespaces: libc::c_int, cgroup: Option<&OwnedFd>) -> io::Result<Option<(i32, OwnedFd)>> {
    let mut pidfd: RawFd = -1;
    // SAFETY: zero is valid for a structure of integers.
    let mut args: libc::clone_args = unsafe { std::mem::zeroed() };
    args.flags = (namespaces | libc::CLONE_PIDFD) as u64;
    args.pidfd = &raw mut pidfd as u64;
    args.exit_signal = libc::SIGCHLD as u64;
    if let Some(cgroup) = cgroup {
        const CLONE_INTO_CGROUP: u64 = 0x2_0000_0000; // the musl part of `libc` lacks it
        args.flags |= CLONE_INTO_CGROUP;
        args.cgroup = cgroup.as_raw_fd() as u64;
    }
    // SAFETY: without CLONE_VM the child gets its own copy of memory, as with fork.
    let pid = check(unsafe { libc::syscall(libc::SYS_clone3, &raw mut args, size_of_val(&args)) })?;
    // SAFETY: in the parent, the kernel just gave us this descriptor.
    Ok((pid != 0).then(|| (pid as i32, unsafe { OwnedFd::from_raw_fd(pidfd) })))
}

pub fn mount(kind: &CStr, target: &Path, flags: libc::c_ulong, options: &CStr) -> io::Result<()> {
    let target = c_path(target);
    // SAFETY: every pointer is a C string that outlives the call.
    check(
        unsafe { libc::mount(kind.as_ptr(), target.as_ptr(), kind.as_ptr(), flags, options.as_ptr().cast()) }.into(),
    )?;
    Ok(())
}

/// Copies the mount that shows `path`, with everything mounted below it, without attaching it anywhere.
pub fn clone_mount(path: &Path) -> io::Result<OwnedFd> {
    let path = c_path(path);
    let flags = libc::OPEN_TREE_CLONE | libc::OPEN_TREE_CLOEXEC | libc::AT_RECURSIVE as u32;
    // SAFETY: `path` is a C string that outlives the call; the result is a new descriptor.
    unsafe {
        let fd = check(libc::syscall(libc::SYS_open_tree, libc::AT_FDCWD, path.as_ptr(), flags))?;
        Ok(OwnedFd::from_raw_fd(fd as RawFd))
    }
}

pub fn attach_mount(mount: &OwnedFd, target: &Path) -> io::Result<()> {
    let target = c_path(target);
    // SAFETY: both strings outlive the call.
    check(unsafe {
        libc::syscall(
            libc::SYS_move_mount,
            mount.as_raw_fd(),
            c"".as_ptr(),
            libc::AT_FDCWD,
            target.as_ptr(),
            libc::MOVE_MOUNT_F_EMPTY_PATH,
        )
    })?;
    Ok(())
}

/// Changes the attributes of the mount at `path` and of everything mounted below it.
pub fn set_mount(path: &Path, set: u64, clear: u64) -> io::Result<()> {
    let path = c_path(path);
    // SAFETY: zero is valid for a structure of integers; the string and structure outlive the call.
    unsafe {
        let mut attributes: libc::mount_attr = std::mem::zeroed();
        attributes.attr_set = set;
        attributes.attr_clr = clear;
        check(libc::syscall(
            libc::SYS_mount_setattr,
            libc::AT_FDCWD,
            path.as_ptr(),
            libc::AT_RECURSIVE,
            &raw const attributes,
            size_of_val(&attributes),
        ))?;
    }
    Ok(())
}

/// Two connected ends that keep messages apart. The first learns the real process id of each sender.
pub fn message_pair() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut ends = [0; 2];
    // SAFETY: the kernel fills the two descriptors, and `on` outlives the call that reads it.
    unsafe {
        check(libc::socketpair(libc::AF_UNIX, libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC, 0, ends.as_mut_ptr()).into())?;
        let (ours, theirs) = (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1]));
        let on: libc::c_int = 1;
        let length = size_of_val(&on) as libc::socklen_t;
        check(
            libc::setsockopt(ours.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PASSCRED, (&raw const on).cast(), length)
                .into(),
        )?;
        Ok((ours, theirs))
    }
}

/// Room for one descriptor and one set of credentials, aligned as the kernel wants.
type Control = [u64; 16];

pub fn send(socket: &OwnedFd, text: &[u8], descriptor: Option<&OwnedFd>) -> io::Result<()> {
    let mut control: Control = [0; 16];
    let mut part = libc::iovec { iov_base: text.as_ptr().cast_mut().cast(), iov_len: text.len() };
    // SAFETY: the header points at buffers that outlive the call, and CMSG_* stay inside `control`,
    // which has room for one descriptor.
    unsafe {
        let mut message: libc::msghdr = std::mem::zeroed();
        message.msg_iov = &raw mut part;
        message.msg_iovlen = 1;
        if let Some(descriptor) = descriptor {
            message.msg_control = control.as_mut_ptr().cast();
            message.msg_controllen = libc::CMSG_SPACE(4) as _;
            let header = libc::CMSG_FIRSTHDR(&raw const message);
            (*header).cmsg_level = libc::SOL_SOCKET;
            (*header).cmsg_type = libc::SCM_RIGHTS;
            (*header).cmsg_len = libc::CMSG_LEN(4) as _;
            libc::CMSG_DATA(header).cast::<RawFd>().write_unaligned(descriptor.as_raw_fd());
        }
        check(libc::sendmsg(socket.as_raw_fd(), &raw const message, libc::MSG_NOSIGNAL) as libc::c_long)?;
    }
    Ok(())
}

pub struct Message {
    pub text: Vec<u8>,
    pub sender: i32,
    pub descriptor: Option<OwnedFd>,
}

/// Waits for the next message; `None` once every other end is closed.
pub fn receive(socket: &OwnedFd) -> io::Result<Option<Message>> {
    let mut control: Control = [0; 16];
    let mut text = vec![0; 4096];
    let mut part = libc::iovec { iov_base: text.as_mut_ptr().cast(), iov_len: text.len() };
    let (mut sender, mut descriptor) = (0, None);
    // SAFETY: the header points at buffers that outlive the call; the kernel says how much of `control` it
    // filled, CMSG_* walk only that part, and each payload has the type its header names.
    let length = unsafe {
        let mut message: libc::msghdr = std::mem::zeroed();
        message.msg_iov = &raw mut part;
        message.msg_iovlen = 1;
        message.msg_control = control.as_mut_ptr().cast();
        message.msg_controllen = size_of_val(&control) as _;
        let length =
            check(libc::recvmsg(socket.as_raw_fd(), &raw mut message, libc::MSG_CMSG_CLOEXEC) as libc::c_long)?;
        let mut header = libc::CMSG_FIRSTHDR(&raw const message);
        while !header.is_null() {
            let data = libc::CMSG_DATA(header);
            match (*header).cmsg_type {
                libc::SCM_CREDENTIALS => sender = data.cast::<libc::ucred>().read_unaligned().pid,
                libc::SCM_RIGHTS => descriptor = Some(OwnedFd::from_raw_fd(data.cast::<RawFd>().read_unaligned())),
                _ => {}
            }
            header = libc::CMSG_NXTHDR(&raw const message, header);
        }
        length as usize
    };
    text.truncate(length);
    Ok((length > 0).then_some(Message { text, sender, descriptor }))
}
