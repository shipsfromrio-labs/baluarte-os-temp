//! The system calls a command may not make. A refused call is reported to the launcher, which records it
//! and answers "not permitted".

use std::io;
use std::os::fd::{FromRawFd, OwnedFd, RawFd};

use crate::sys::check;

/// Doors into the kernel that a build, a test or an editor does not need. Most already ask for
/// privileges a cell lacks; refusing them here also hides their bugs.
const DENIED: &[(libc::c_long, &str)] = &[
    (libc::SYS_acct, "acct"),
    (libc::SYS_add_key, "add_key"),
    (libc::SYS_adjtimex, "adjtimex"),
    (libc::SYS_bpf, "bpf"),
    (libc::SYS_chroot, "chroot"),
    (libc::SYS_clock_adjtime, "clock_adjtime"),
    (libc::SYS_clock_settime, "clock_settime"),
    (libc::SYS_delete_module, "delete_module"),
    (libc::SYS_fanotify_init, "fanotify_init"),
    (libc::SYS_finit_module, "finit_module"),
    (libc::SYS_fsconfig, "fsconfig"),
    (libc::SYS_fsmount, "fsmount"),
    (libc::SYS_fsopen, "fsopen"),
    (libc::SYS_fspick, "fspick"),
    (libc::SYS_init_module, "init_module"),
    (libc::SYS_io_uring_enter, "io_uring_enter"),
    (libc::SYS_io_uring_register, "io_uring_register"),
    (libc::SYS_io_uring_setup, "io_uring_setup"),
    (libc::SYS_ioperm, "ioperm"),
    (libc::SYS_iopl, "iopl"),
    (libc::SYS_kexec_file_load, "kexec_file_load"),
    (libc::SYS_kexec_load, "kexec_load"),
    (libc::SYS_keyctl, "keyctl"),
    (libc::SYS_modify_ldt, "modify_ldt"),
    (libc::SYS_mount, "mount"),
    (libc::SYS_mount_setattr, "mount_setattr"),
    (libc::SYS_move_mount, "move_mount"),
    (libc::SYS_open_by_handle_at, "open_by_handle_at"),
    (libc::SYS_open_tree, "open_tree"),
    (467, "open_tree_attr"),
    (libc::SYS_perf_event_open, "perf_event_open"),
    (libc::SYS_pivot_root, "pivot_root"),
    (libc::SYS_quotactl, "quotactl"),
    (libc::SYS_quotactl_fd, "quotactl_fd"),
    (libc::SYS_reboot, "reboot"),
    (libc::SYS_request_key, "request_key"),
    (libc::SYS_setdomainname, "setdomainname"),
    (libc::SYS_sethostname, "sethostname"),
    (libc::SYS_setns, "setns"),
    (libc::SYS_settimeofday, "settimeofday"),
    (libc::SYS_swapoff, "swapoff"),
    (libc::SYS_swapon, "swapon"),
    (libc::SYS_syslog, "syslog"),
    (libc::SYS_umount2, "umount2"),
    (libc::SYS_unshare, "unshare"),
    (libc::SYS_userfaultfd, "userfaultfd"),
    (libc::SYS_vhangup, "vhangup"),
];

/// The number of an argument, and bits of it.
type Bits = (u32, u32);

/// Makes a program run as its owner, or with its group, whoever starts it. Left where others can reach it, it would
/// lend them this user.
const SET_ID: u32 = libc::S_ISUID | libc::S_ISGID;
/// Without one of these, `open` ignores the mode, and what is there may be anything.
const CREATES: u32 = (libc::O_CREAT | (libc::O_TMPFILE & !libc::O_DIRECTORY)) as u32;

/// Calls refused only when each of these arguments has one of its bits. The kernel no longer remembers that such a call
/// passes and runs the filter each time, so the most common one comes first. `mkdir` drops these bits by itself.
const DENIED_WITH: &[(libc::c_long, &str, &[Bits])] = &[
    (libc::SYS_openat, "openat of a set-user-id file", &[(2, CREATES), (3, SET_ID)]),
    (libc::SYS_open, "open of a set-user-id file", &[(1, CREATES), (2, SET_ID)]),
    (libc::SYS_creat, "creat of a set-user-id file", &[(1, SET_ID)]),
    (libc::SYS_mknod, "mknod of a set-user-id file", &[(1, SET_ID)]),
    (libc::SYS_mknodat, "mknodat of a set-user-id file", &[(2, SET_ID)]),
    (libc::SYS_chmod, "chmod to set-user-id", &[(1, SET_ID)]),
    (libc::SYS_fchmod, "fchmod to set-user-id", &[(1, SET_ID)]),
    (libc::SYS_fchmodat, "fchmodat to set-user-id", &[(2, SET_ID)]),
    (libc::SYS_fchmodat2, "fchmodat2 to set-user-id", &[(2, SET_ID)]),
    (libc::SYS_memfd_create, "memfd_create of a program", &[(1, libc::MFD_EXEC)]),
];

/// Refused only on the machine's network, which a cell is on when its policy lists ports. A socket that listens without
/// a port gets a free one, and Landlock sees only those that ask for one. The filter cannot tell what kind of socket it
/// is, so local ones do not listen there either.
const LISTEN: (libc::c_long, &str) = (libc::SYS_listen, "listen");

/// Of the kinds of socket, only these and the internet belong to the command's own network. AF_VSOCK, for one, would
/// reach the hypervisor through any network namespace.
const FAMILIES: &[libc::c_int] = &[libc::AF_UNIX, libc::AF_NETLINK];

/// Of the internet, only streams and datagrams, and no ICMP. Landlock checks the ports of TCP and UDP, and lets
/// everything else go to any address.
const INTERNET: [libc::c_int; 2] = [libc::AF_INET, libc::AF_INET6];

/// The part of a socket's type that is not a flag, such as SOCK_CLOEXEC.
const TYPE: u32 = 0xf;

/// The last call this list was reviewed against. A newer one does not exist, as far as a cell can tell.
const LAST_REVIEWED: u32 = 471;

const X32: u32 = 0x4000_0000;
const ARCH: u32 = 0xc000_003e;

const LOAD: u16 = (libc::BPF_LD | libc::BPF_W | libc::BPF_ABS) as u16;
const RETURN: u16 = (libc::BPF_RET | libc::BPF_K) as u16;
const EQUAL: u16 = (libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K) as u16;
const GREATER: u16 = (libc::BPF_JMP | libc::BPF_JGT | libc::BPF_K) as u16;

const ANY_BIT: u16 = (libc::BPF_JMP | libc::BPF_JSET | libc::BPF_K) as u16;
const KEEP: u16 = (libc::BPF_ALU | libc::BPF_AND | libc::BPF_K) as u16;

fn program(machine_network: bool) -> Vec<libc::sock_filter> {
    let op = |code, jt, jf, k| libc::sock_filter { code, jt, jf, k };
    let missing = libc::SECCOMP_RET_ERRNO | libc::ENOSYS as u32;
    let mut code = vec![
        op(LOAD, 0, 0, 4), // seccomp_data.arch
        op(EQUAL, 1, 0, ARCH),
        op(RETURN, 0, 0, libc::SECCOMP_RET_KILL_PROCESS),
        op(LOAD, 0, 0, 0), // seccomp_data.nr
        op(GREATER, 0, 1, LAST_REVIEWED.min(X32)),
        op(RETURN, 0, 0, missing),
    ];
    for (number, _, conditions) in DENIED_WITH {
        let length = 2 * conditions.len() as u8;
        code.push(op(EQUAL, 0, length + 2, *number as u32));
        for (at, (argument, bits)) in conditions.iter().enumerate() {
            code.push(op(LOAD, 0, 0, 16 + 8 * argument)); // the low half of seccomp_data.args[argument]
            code.push(op(ANY_BIT, 0, length - 2 * at as u8 - 1, *bits));
        }
        code.push(op(RETURN, 0, 0, libc::SECCOMP_RET_USER_NOTIF));
        code.push(op(RETURN, 0, 0, libc::SECCOMP_RET_ALLOW));
    }
    // This one has its mode behind a pointer, where a filter cannot look. Programs know older kernels, which lack it,
    // and then use `openat`.
    code.push(op(EQUAL, 0, 1, libc::SYS_openat2 as u32));
    code.push(op(RETURN, 0, 0, missing));
    for (number, _) in DENIED.iter().chain(machine_network.then_some(&LISTEN)) {
        code.push(op(EQUAL, 0, 1, *number as u32));
        code.push(op(RETURN, 0, 0, libc::SECCOMP_RET_USER_NOTIF));
    }
    code.push(op(EQUAL, 1, 0, libc::SYS_socket as u32));
    code.push(op(RETURN, 0, 0, libc::SECCOMP_RET_ALLOW));
    code.push(op(LOAD, 0, 0, 16)); // the low half of seccomp_data.args[0]
    for family in FAMILIES {
        code.push(op(EQUAL, 0, 1, *family as u32));
        code.push(op(RETURN, 0, 0, libc::SECCOMP_RET_ALLOW));
    }
    code.extend([
        op(EQUAL, 2, 0, INTERNET[0] as u32),
        op(EQUAL, 1, 0, INTERNET[1] as u32),
        op(RETURN, 0, 0, libc::SECCOMP_RET_USER_NOTIF),
        op(LOAD, 0, 0, 24), // the low half of seccomp_data.args[1]
        op(KEEP, 0, 0, TYPE),
        op(EQUAL, 2, 0, libc::SOCK_STREAM as u32),
        op(EQUAL, 1, 0, libc::SOCK_DGRAM as u32),
        op(RETURN, 0, 0, libc::SECCOMP_RET_USER_NOTIF),
        op(LOAD, 0, 0, 32), // the low half of seccomp_data.args[2]
        op(EQUAL, 1, 0, libc::IPPROTO_ICMP as u32),
        op(EQUAL, 0, 1, libc::IPPROTO_ICMPV6 as u32),
        op(RETURN, 0, 0, libc::SECCOMP_RET_USER_NOTIF),
        op(RETURN, 0, 0, libc::SECCOMP_RET_ALLOW),
    ]);
    code
}

/// Applies the filter to this process and returns the descriptor where refused calls show up.
pub fn install(machine_network: bool) -> io::Result<OwnedFd> {
    let mut code = program(machine_network);
    let filter = libc::sock_fprog { len: code.len() as u16, filter: code.as_mut_ptr() };
    // SAFETY: `filter` points to `code`, which outlives the call; the kernel copies it.
    let fd = check(unsafe {
        libc::syscall(
            libc::SYS_seccomp,
            libc::SECCOMP_SET_MODE_FILTER,
            libc::SECCOMP_FILTER_FLAG_NEW_LISTENER,
            &raw const filter,
        )
    })?;
    // SAFETY: the kernel just gave us this descriptor.
    Ok(unsafe { OwnedFd::from_raw_fd(fd as RawFd) })
}

/// Reads one refused call, answers it and returns its name. `None` if the caller died meanwhile.
pub fn refuse(listener: RawFd) -> Option<String> {
    // SAFETY: both structures are plain integers, for which zero is valid, and the kernel wants the
    // request zeroed; the ioctls read and write exactly these types.
    unsafe {
        let mut request: libc::seccomp_notif = std::mem::zeroed();
        check(libc::ioctl(listener, libc::SECCOMP_IOCTL_NOTIF_RECV, &raw mut request).into()).ok()?;
        let mut answer: libc::seccomp_notif_resp = std::mem::zeroed();
        answer.id = request.id;
        answer.error = -libc::EPERM;
        check(libc::ioctl(listener, libc::SECCOMP_IOCTL_NOTIF_SEND, &raw mut answer).into()).ok()?;
        Some(name(request.data.nr.into(), request.data.args[0]))
    }
}

fn name(number: libc::c_long, argument: u64) -> String {
    let always = DENIED.iter().chain([&LISTEN]).find(|(denied, _)| *denied == number).map(|(_, name)| *name);
    let sometimes = DENIED_WITH.iter().find(|(denied, ..)| *denied == number).map(|(_, name, _)| *name);
    match always.or(sometimes) {
        Some(name) => name.into(),
        None if INTERNET.contains(&(argument as i32)) => "socket that is neither TCP nor UDP".into(),
        None => format!("socket of family {argument}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the program as the kernel would, for the few instructions it uses.
    fn verdict(arch: u32, number: u32, arguments: &[u32]) -> u32 {
        run(&program(false), arch, number, arguments)
    }

    fn run(code: &[libc::sock_filter], arch: u32, number: u32, arguments: &[u32]) -> u32 {
        let (mut at, mut value) = (0, 0);
        loop {
            let op = code[at];
            at += 1;
            match op.code {
                LOAD if op.k < 8 => value = [number, arch][op.k as usize / 4],
                LOAD => value = arguments.get((op.k as usize - 16) / 8).copied().unwrap_or_default(),
                KEEP => value &= op.k,
                RETURN => return op.k,
                EQUAL => at += usize::from(if value == op.k { op.jt } else { op.jf }),
                ANY_BIT => at += usize::from(if value & op.k != 0 { op.jt } else { op.jf }),
                GREATER => at += usize::from(if value > op.k { op.jt } else { op.jf }),
                other => panic!("unexpected instruction {other}"),
            }
        }
    }

    #[test]
    fn ordinary_calls_pass_and_listed_ones_do_not() {
        assert_eq!(verdict(ARCH, libc::SYS_openat as u32, &[]), libc::SECCOMP_RET_ALLOW);
        for (number, _) in DENIED {
            assert_eq!(verdict(ARCH, *number as u32, &[]), libc::SECCOMP_RET_USER_NOTIF);
        }
    }

    #[test]
    fn nobody_listens_on_the_network_of_the_machine() {
        let listen = |machine_network| run(&program(machine_network), ARCH, libc::SYS_listen as u32, &[]);
        assert_eq!([listen(false), listen(true)], [libc::SECCOMP_RET_ALLOW, libc::SECCOMP_RET_USER_NOTIF]);
    }

    #[test]
    fn other_numberings_of_the_same_calls_do_not_pass() {
        let missing = libc::SECCOMP_RET_ERRNO | libc::ENOSYS as u32;
        assert_eq!(verdict(0x4000_0003, 21, &[]), libc::SECCOMP_RET_KILL_PROCESS); // 32-bit mount
        assert_eq!(verdict(ARCH, X32 | libc::SYS_mount as u32, &[]), missing);
        assert_eq!(verdict(ARCH, LAST_REVIEWED + 1, &[]), missing);
    }

    #[test]
    fn memory_files_are_data() {
        let create = libc::SYS_memfd_create as u32;
        assert_eq!(verdict(ARCH, create, &[0, libc::MFD_CLOEXEC]), libc::SECCOMP_RET_ALLOW);
        assert_eq!(verdict(ARCH, create, &[0, libc::MFD_CLOEXEC | libc::MFD_EXEC]), libc::SECCOMP_RET_USER_NOTIF);
    }

    #[test]
    fn no_call_makes_a_set_user_id_file() {
        let created = (libc::O_CREAT | libc::O_WRONLY) as u32;
        for (mode, expected) in [
            (0o755, libc::SECCOMP_RET_ALLOW),
            (0o1777, libc::SECCOMP_RET_ALLOW),
            (libc::SYS_mount as u32, libc::SECCOMP_RET_ALLOW), // a mode is not taken for the number of a call
            (0o4755, libc::SECCOMP_RET_USER_NOTIF),
            (0o2755, libc::SECCOMP_RET_USER_NOTIF),
        ] {
            for call in [libc::SYS_chmod, libc::SYS_fchmod, libc::SYS_creat, libc::SYS_mknod] {
                assert_eq!(verdict(ARCH, call as u32, &[0, mode]), expected);
            }
            for call in [libc::SYS_fchmodat, libc::SYS_fchmodat2, libc::SYS_mknodat] {
                assert_eq!(verdict(ARCH, call as u32, &[0, 0, mode]), expected);
            }
            assert_eq!(verdict(ARCH, libc::SYS_open as u32, &[0, created, mode]), expected);
            assert_eq!(verdict(ARCH, libc::SYS_openat as u32, &[0, 0, created, mode]), expected);
            assert_eq!(verdict(ARCH, libc::SYS_openat as u32, &[0, 0, libc::O_TMPFILE as u32, mode]), expected);
        }
        // What an `open` that creates nothing has for a mode is left over from something else.
        let folder = libc::O_DIRECTORY as u32;
        assert_eq!(verdict(ARCH, libc::SYS_openat as u32, &[0, 0, folder, 0o4755]), libc::SECCOMP_RET_ALLOW);
        let missing = libc::SECCOMP_RET_ERRNO | libc::ENOSYS as u32;
        assert_eq!(verdict(ARCH, libc::SYS_openat2 as u32, &[]), missing);
    }

    fn socket(family: i32, kind: i32, protocol: i32) -> u32 {
        verdict(ARCH, libc::SYS_socket as u32, &[family as u32, kind as u32, protocol as u32])
    }

    #[test]
    fn only_listed_families_of_socket_pass() {
        assert_eq!(socket(libc::AF_UNIX, libc::SOCK_SEQPACKET, 0), libc::SECCOMP_RET_ALLOW);
        assert_eq!(socket(libc::AF_NETLINK, libc::SOCK_RAW, 0), libc::SECCOMP_RET_ALLOW);
        assert_eq!(socket(libc::AF_VSOCK, libc::SOCK_STREAM, 0), libc::SECCOMP_RET_USER_NOTIF);
        assert_eq!(socket(libc::AF_PACKET, libc::SOCK_DGRAM, 0), libc::SECCOMP_RET_USER_NOTIF);
    }

    #[test]
    fn only_sockets_with_ports_reach_the_internet() {
        const OLD_PACKET: i32 = 10; // SOCK_PACKET, which the kernel turns into AF_PACKET
        for family in INTERNET {
            for flags in [0, libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK] {
                assert_eq!(socket(family, libc::SOCK_STREAM | flags, 0), libc::SECCOMP_RET_ALLOW);
                assert_eq!(socket(family, libc::SOCK_DGRAM | flags, libc::IPPROTO_UDP), libc::SECCOMP_RET_ALLOW);
                for protocol in [libc::IPPROTO_ICMP, libc::IPPROTO_ICMPV6] {
                    assert_eq!(socket(family, libc::SOCK_DGRAM | flags, protocol), libc::SECCOMP_RET_USER_NOTIF);
                }
                for kind in [libc::SOCK_RAW, OLD_PACKET] {
                    assert_eq!(socket(family, kind | flags, libc::IPPROTO_UDP), libc::SECCOMP_RET_USER_NOTIF);
                }
            }
        }
    }
}
