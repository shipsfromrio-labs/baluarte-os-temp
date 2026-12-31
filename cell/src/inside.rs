//! Everything that happens inside the new namespaces: the view of the files, and the first process, which
//! starts the command and ends with it. When that process ends, the kernel ends all the others.

use std::ffi::CString;
use std::fs;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::ptr;

use landlock::{
    ABI, Access, AccessFs, AccessNet, BitFlags, CompatLevel, Compatible, NetPort, PathBeneath, PathFd, Ruleset,
    RulesetAttr, RulesetCreatedAttr, Scope,
};

use crate::filter;
use crate::policy::Policy;
use crate::sys::{self, check};

/// The Landlock version this program was written for. The system ships its own kernel, so an older one is
/// an error and never a weaker cell.
const LANDLOCK: ABI = ABI::V10;

/// Folders replaced by empty ones: they hold other people's files and the sockets of running services.
const EMPTY: &[&str] = &["/run", "/home", "/root"];
/// Folders replaced by empty ones that the command may fill.
const SCRATCH: &[&str] = &["/tmp", "/var/tmp", "/dev/shm"];
/// The list of libraries that every program asks for as it starts. It says nothing of anybody, and refusing it
/// put a line in the report of every command.
const LIBRARIES: &str = "/etc/ld.so.cache";
const DEVICES: &[&str] = &["/dev/null", "/dev/zero", "/dev/full", "/dev/random", "/dev/urandom"];

pub struct Command {
    pub program: PathBuf,
    pub arguments: Vec<CString>,
    pub environment: Vec<CString>,
    pub folder: PathBuf,
}

type Step<T> = Result<T, String>;

trait Explain<T> {
    fn explain(self, what: &str) -> Step<T>;
}

impl<T, E: std::fmt::Display> Explain<T> for Result<T, E> {
    fn explain(self, what: &str) -> Step<T> {
        self.map_err(|error| format!("{what}: {error}"))
    }
}

/// The first process of the cell. Never returns.
pub fn first_process(policy: &Policy, command: &Command, user: (u32, u32), socket: &OwnedFd) -> ! {
    let outcome = prepare(policy, command, user).and_then(|()| run(policy, command, socket));
    let report = match outcome {
        Ok(status) => format!("exit {status}"),
        Err(error) => format!("error {error}"),
    };
    let _ = sys::send(socket, report.as_bytes(), None);
    // SAFETY: ends this process at once; nothing here needs to run on the way out.
    unsafe { libc::_exit(0) }
}

fn prepare(policy: &Policy, command: &Command, (uid, gid): (u32, u32)) -> Step<()> {
    // Keep our privileges over the new namespaces while changing user; the command loses them when it starts.
    const SECBIT_NO_SETUID_FIXUP: libc::c_ulong = 1 << 2;
    // SAFETY: calls with plain integers.
    unsafe {
        check(libc::prctl(libc::PR_SET_SECUREBITS, SECBIT_NO_SETUID_FIXUP).into()).explain("securebits")?;
        libc::setgroups(0, ptr::null()); // refused when we did not start as root, and then harmless
        check(libc::setresgid(gid, gid, gid).into()).explain("group")?;
        check(libc::setresuid(uid, uid, uid).into()).explain("user")?;
        check(libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL).into()).explain("parent death signal")?;
    }
    view(policy)?;
    if policy.connect.is_empty() {
        loopback_up().explain("loopback")?;
    }
    std::env::set_current_dir(&command.folder).explain(&format!("cd {}", command.folder.display()))
}

fn shown_as(path: &Path) -> String {
    format!("showing {}", path.display())
}

fn as_it_is(path: &Path) -> String {
    format!("keeping {}", path.display())
}

/// Builds what the command sees: the system read-only, the policy's folders on top, and nothing in the
/// places where secrets and sockets live. Landlock then decides what may be opened.
fn view(policy: &Policy) -> Step<()> {
    sys::mount(c"none", Path::new("/"), libc::MS_REC | libc::MS_PRIVATE, c"").explain("private mounts")?;

    let replaced = |path: &Path| EMPTY.iter().chain(SCRATCH).any(|folder| path.starts_with(folder));
    let shown = policy.read.iter().chain(&policy.execute).filter(|path| replaced(path));
    let mut kept: Vec<&PathBuf> = policy.write.iter().chain(shown).collect();
    kept.retain(|path| !SCRATCH.iter().any(|folder| path.as_path() == Path::new(folder)));
    kept.sort();
    kept.dedup();
    let clones = kept.iter().map(|path| sys::clone_mount(path).explain(&shown_as(path))).collect::<Step<Vec<_>>>()?;
    let folders = kept.iter().map(|path| path.is_dir()).collect::<Vec<_>>();

    let flags = libc::MS_NOSUID | libc::MS_NODEV;
    for folder in EMPTY.iter().chain(SCRATCH).map(Path::new).filter(|folder| folder.is_dir()) {
        sys::mount(c"tmpfs", folder, flags, c"mode=0755,size=50%").explain(&shown_as(folder))?;
    }
    for ((path, clone), folder) in kept.iter().zip(&clones).zip(folders) {
        if replaced(path) && !path.exists() {
            fs::create_dir_all(if folder { path } else { path.parent().unwrap_or(path) }).explain(&shown_as(path))?;
            if !folder {
                fs::write(path, "").explain(&shown_as(path))?;
            }
        }
        sys::attach_mount(clone, path).explain(&shown_as(path))?;
    }

    sys::mount(c"proc", Path::new("/proc"), flags | libc::MS_NOEXEC, c"").explain("/proc")?;
    // Inside another user namespace the command would be root again, over a large part of the kernel.
    fs::write("/proc/sys/user/max_user_namespaces", "0").explain("user namespaces")?;
    // A program that watches files takes one of these, and those of a cell count for its launcher too. The kernel gives
    // 128 to all the programs of a user together, so what works elsewhere works here.
    fs::write("/proc/sys/user/max_inotify_instances", "128").explain("inotify instances")?;
    // Landlock does not see programs run from memory. The system makes memory files data unless the program
    // asks otherwise, and the filter refuses that request. So no memory file starts by itself. The dynamic loader can
    // still map one, and an interpreter can run machine code from its own memory: the rest of the cell holds such code.
    let data_only = fs::read_to_string("/proc/sys/vm/memfd_noexec").explain("memory files")?;
    if data_only.trim() == "0" {
        return Err("the system must set vm.memfd_noexec to 1 or 2".into());
    }

    sys::set_mount(Path::new("/"), libc::MOUNT_ATTR_RDONLY | libc::MOUNT_ATTR_NOSUID, 0).explain("read-only system")?;
    let scratch = SCRATCH.iter().map(Path::new).filter(|folder| folder.is_dir());
    for path in policy.write.iter().map(PathBuf::as_path).chain(scratch) {
        // Landlock stops `execve`, and this stops the dynamic loader from doing the same by hand.
        let runs = policy.execute.iter().any(|folder| path.starts_with(folder) || folder.starts_with(path));
        let set = libc::MOUNT_ATTR_NODEV | if runs { 0 } else { libc::MOUNT_ATTR_NOEXEC };
        sys::set_mount(path, set, libc::MOUNT_ATTR_RDONLY).explain(&shown_as(path))?;
    }
    // A mount cannot be renamed or deleted from inside. A copy of a mount has its attributes, set just above.
    for path in policy.held() {
        // A link leads to what the policy does not name, and another name of the same file could still be written to.
        let found = fs::symlink_metadata(path).explain(&as_it_is(path))?;
        if found.is_symlink() || (found.is_file() && found.nlink() > 1) {
            return Err(format!("{}: it is a link", as_it_is(path)));
        }
        let clone = sys::clone_mount(path).explain(&as_it_is(path))?;
        sys::attach_mount(&clone, path).explain(&as_it_is(path))?;
    }
    for path in &policy.keep {
        sys::set_mount(path, libc::MOUNT_ATTR_RDONLY, 0).explain(&as_it_is(path))?;
    }
    Ok(())
}

fn loopback_up() -> io::Result<()> {
    // SAFETY: `ifreq` is plain data for which zero is valid, and it outlives the ioctl.
    unsafe {
        let socket = check(libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0).into())? as i32;
        let mut request: libc::ifreq = std::mem::zeroed();
        request.ifr_name[0] = b'l'.cast_signed();
        request.ifr_name[1] = b'o'.cast_signed();
        request.ifr_ifru.ifru_flags = libc::IFF_UP as libc::c_short;
        let result = check(libc::ioctl(socket, libc::SIOCSIFFLAGS as _, &raw const request).into());
        libc::close(socket);
        result.map(drop)
    }
}

/// Starts the command and collects every process that ends until the command itself does.
fn run(policy: &Policy, command: &Command, socket: &OwnedFd) -> Step<i32> {
    // SAFETY: this process has a single thread.
    let child = check(unsafe { libc::fork() }.into()).explain("fork")? as i32;
    if child == 0 {
        let error = start(policy, command, socket).unwrap_err();
        let _ = sys::send(socket, format!("error {error}").as_bytes(), None);
        // SAFETY: as in `first_process`.
        unsafe { libc::_exit(127) }
    }
    loop {
        let mut status = 0;
        // SAFETY: `status` outlives the call.
        let ended = check(unsafe { libc::waitpid(-1, &raw mut status, 0) }.into()).explain("wait")? as i32;
        if ended == child {
            return Ok(if libc::WIFSIGNALED(status) {
                128 + libc::WTERMSIG(status)
            } else {
                libc::WEXITSTATUS(status)
            });
        }
    }
}

/// Keeps the memory of a program that crashes off the disk, where the system would put it, outside the cell. With 1 the
/// kernel does not start the program that keeps such copies. With 0 it does, and that program keeps nothing. So a limit
/// that is already 0 may stay, and nobody inside can raise either.
fn no_memory_on_disk() -> io::Result<()> {
    // SAFETY: zero is valid for a structure of integers, which outlives both calls.
    unsafe {
        let mut size: libc::rlimit = std::mem::zeroed();
        check(libc::getrlimit(libc::RLIMIT_CORE, &raw mut size).into())?;
        size.rlim_max = size.rlim_max.min(1);
        size.rlim_cur = size.rlim_max;
        check(libc::setrlimit(libc::RLIMIT_CORE, &raw const size).into()).map(drop)
    }
}

/// Gives up everything the policy does not grant and becomes the command.
fn start(policy: &Policy, command: &Command, socket: &OwnedFd) -> Step<std::convert::Infallible> {
    // SAFETY: calls with plain integers.
    unsafe {
        check(libc::setsid().into()).explain("session")?;
        check(libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0).into()).explain("no_new_privs")?;
    }
    no_memory_on_disk().explain("size of memory copies")?;
    let program = sys::c_path(&command.program);
    restrict(policy).explain("landlock")?;
    let refused = filter::install(!policy.connect.is_empty()).explain("seccomp")?;
    sys::send(socket, b"started", Some(&refused)).explain("report")?;
    let pointers = |list: &[CString]| -> Vec<*const libc::c_char> {
        list.iter().map(|text| text.as_ptr()).chain([ptr::null()]).collect()
    };
    let (arguments, environment) = (pointers(&command.arguments), pointers(&command.environment));
    // SAFETY: both lists end in a null pointer and, like the strings, outlive the call. Every descriptor
    // of ours past the standard three closes when the command starts.
    unsafe {
        check(libc::syscall(libc::SYS_close_range, 3, u32::MAX, libc::CLOSE_RANGE_CLOEXEC)).explain("descriptors")?;
        libc::execve(program.as_ptr(), arguments.as_ptr(), environment.as_ptr());
    }
    Err(format!("{}: {}", command.program.display(), io::Error::last_os_error()))
}

fn restrict(policy: &Policy) -> Result<(), Box<dyn std::error::Error>> {
    let read = AccessFs::ReadFile | AccessFs::ReadDir;
    let execute = read | AccessFs::Execute;
    let write = AccessFs::from_all(LANDLOCK)
        & !(AccessFs::Execute | AccessFs::MakeChar | AccessFs::MakeBlock | AccessFs::IoctlDev | AccessFs::ResolveUnix);
    let device = AccessFs::ReadFile | AccessFs::WriteFile;

    let mut ruleset = Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(AccessFs::from_all(LANDLOCK))?
        .scope(Scope::from_all(LANDLOCK))?;
    if !policy.connect.is_empty() {
        ruleset = ruleset.handle_access(AccessNet::from_all(LANDLOCK))?;
    }
    let mut ruleset = ruleset.create()?;
    for port in &policy.connect {
        ruleset = ruleset.add_rule(NetPort::new(*port, AccessNet::ConnectTcp | AccessNet::ConnectSendUdp))?;
    }
    if !policy.connect.is_empty() {
        // Whoever sends a datagram needs a port for the answer. Zero stands for a free one among those that the kernel
        // hands out, never one that another program has.
        ruleset = ruleset.add_rule(NetPort::new(0, AccessNet::BindUdp))?;
    }
    let scratch = SCRATCH.iter().map(Path::new).filter(|folder| folder.is_dir());
    let rules = (policy.read.iter().map(|path| (path.as_path(), read)))
        .chain(policy.execute.iter().map(|path| (path.as_path(), execute)))
        .chain(policy.write.iter().map(|path| (path.as_path(), write)))
        .chain(scratch.map(|path| (path, write)))
        .chain(DEVICES.iter().map(|path| (Path::new(path), device)))
        .chain([(Path::new("/proc"), read)])
        .chain(Some((Path::new(LIBRARIES), read)).filter(|(path, _)| path.is_file()));
    for (path, access) in rules {
        let access: BitFlags<AccessFs> = if path.is_dir() { access } else { access & AccessFs::from_file(LANDLOCK) };
        ruleset = ruleset.add_rule(PathBeneath::new(PathFd::new(path)?, access))?;
    }
    ruleset.restrict_self()?;
    Ok(())
}

/// Waits until the launcher has said who this process is outside.
pub fn wait_for_names(gate: &OwnedFd) {
    let mut byte = 0_u8;
    // SAFETY: reads at most one byte into `byte`.
    unsafe { libc::read(gate.as_raw_fd(), (&raw mut byte).cast(), 1) };
}
