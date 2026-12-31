//! What the first process gives up before it starts anything. Whoever it starts has at most what it has.
//!
//! systemd-nspawn has already taken most rights away (see baluarte-box@.service). It cannot take the right to set up the
//! network, which is needed until now, and it cannot stop a program from making a user namespace. In one of those the
//! program is root again, over the parts of the kernel where most ways out of a container were found.

use std::io;

use crate::sys::check;

const CAP_NET_ADMIN: u32 = 12;

const ARCH: u32 = 0xc000_003e;
const LOAD: u16 = (libc::BPF_LD | libc::BPF_W | libc::BPF_ABS) as u16;
const RETURN: u16 = (libc::BPF_RET | libc::BPF_K) as u16;
const EQUAL: u16 = (libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K) as u16;
const ANY_BIT: u16 = (libc::BPF_JMP | libc::BPF_JSET | libc::BPF_K) as u16;

pub fn confine() -> io::Result<()> {
    // SAFETY: calls with plain integers.
    unsafe {
        check(libc::prctl(libc::PR_CAPBSET_DROP, libc::c_ulong::from(CAP_NET_ADMIN), 0, 0, 0).into())?;
        // Nobody here becomes somebody else by starting a program, and the kernel wants this before a filter.
        check(libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0).into())?;
    }
    give_up(CAP_NET_ADMIN)?;

    let mut code = program();
    let filter = libc::sock_fprog { len: code.len() as u16, filter: code.as_mut_ptr() };
    // SAFETY: `filter` points to `code`, which outlives the call; the kernel copies it.
    check(unsafe { libc::syscall(libc::SYS_seccomp, libc::SECCOMP_SET_MODE_FILTER, 0, &raw const filter) }).map(drop)
}

/// Takes one of the first 32 capabilities away from this process.
fn give_up(capability: u32) -> io::Result<()> {
    /// The version of these structures that has room for 64 capabilities, and this process.
    const HEADER: [u32; 2] = [0x2008_0522, 0];
    // The effective, permitted and inheritable ones: the first 32 of each, and then the others.
    let mut sets = [0_u32; 6];
    // SAFETY: the kernel reads the header, and reads or writes the six numbers. Both outlive the calls.
    unsafe {
        check(libc::syscall(libc::SYS_capget, HEADER.as_ptr(), sets.as_mut_ptr()))?;
        for set in &mut sets[..3] {
            *set &= !(1 << capability);
        }
        check(libc::syscall(libc::SYS_capset, HEADER.as_ptr(), sets.as_ptr()))?;
    }
    Ok(())
}

fn program() -> Vec<libc::sock_filter> {
    let op = |code, jt, jf, k| libc::sock_filter { code, jt, jf, k };
    let refused = libc::SECCOMP_RET_ERRNO | libc::EPERM as u32;
    // The C library then uses clone, whose flags a filter can see.
    let missing = libc::SECCOMP_RET_ERRNO | libc::ENOSYS as u32;
    vec![
        op(LOAD, 0, 0, 4), // seccomp_data.arch
        op(EQUAL, 1, 0, ARCH),
        op(RETURN, 0, 0, libc::SECCOMP_RET_KILL_PROCESS),
        op(LOAD, 0, 0, 0), // seccomp_data.nr
        op(EQUAL, 0, 1, libc::SYS_clone3 as u32),
        op(RETURN, 0, 0, missing),
        op(EQUAL, 1, 0, libc::SYS_unshare as u32),
        op(EQUAL, 0, 3, libc::SYS_clone as u32),
        op(LOAD, 0, 0, 16), // the low half of seccomp_data.args[0]
        op(ANY_BIT, 0, 1, libc::CLONE_NEWUSER as u32),
        op(RETURN, 0, 0, refused),
        op(RETURN, 0, 0, libc::SECCOMP_RET_ALLOW),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the program as the kernel would, for the few instructions it uses.
    fn verdict(arch: u32, number: libc::c_long, argument: libc::c_int) -> u32 {
        let code = program();
        let (mut at, mut value) = (0, 0);
        loop {
            let op = code[at];
            at += 1;
            match op.code {
                LOAD => value = [number as u32, arch, 0, 0, argument as u32][op.k as usize / 4],
                RETURN => return op.k,
                EQUAL => at += usize::from(if value == op.k { op.jt } else { op.jf }),
                ANY_BIT => at += usize::from(if value & op.k != 0 { op.jt } else { op.jf }),
                other => panic!("unexpected instruction {other}"),
            }
        }
    }

    #[test]
    fn a_new_user_namespace_is_refused_and_a_new_process_is_not() {
        let refused = libc::SECCOMP_RET_ERRNO | libc::EPERM as u32;
        let missing = libc::SECCOMP_RET_ERRNO | libc::ENOSYS as u32;
        assert_eq!(verdict(ARCH, libc::SYS_clone, libc::CLONE_NEWUSER | libc::SIGCHLD), refused);
        assert_eq!(verdict(ARCH, libc::SYS_unshare, libc::CLONE_NEWUSER), refused);
        assert_eq!(verdict(ARCH, libc::SYS_clone3, 0), missing);
        assert_eq!(verdict(ARCH, libc::SYS_clone, libc::CLONE_VM | libc::SIGCHLD), libc::SECCOMP_RET_ALLOW);
        assert_eq!(verdict(ARCH, libc::SYS_openat, libc::CLONE_NEWUSER), libc::SECCOMP_RET_ALLOW);
        assert_eq!(verdict(0x4000_0003, libc::SYS_openat, 0), libc::SECCOMP_RET_KILL_PROCESS);
    }
}
