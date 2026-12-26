//! Times every way to give an agent its own copy of a repository. Runs as root in a throwaway virtual machine;
//! see `bench/copies.py`.
//!
//! ```text
//! copies FOLDER ROUNDS     FOLDER is an empty filesystem; on btrfs, a snapshot is one of the ways
//! ```
//!
//! How long `git status` takes in the new copy is told apart: where the files look new to git, it reads every one
//! of them again.

use std::fs::{self, File};
use std::io;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

const FILES: usize = 28_000;
const FILES_IN_A_FOLDER: usize = 20;
const ONE_FILE: &str = "folder-0/file-0.txt";

const SUBVOLUME_CREATE: u32 = 0x5000_940e;
const SNAPSHOT_CREATE: u32 = 0x5000_9417;
const SNAPSHOT_DESTROY: u32 = 0x5000_940f;

fn main() -> io::Result<()> {
    let arguments: Vec<String> = std::env::args().collect();
    let [_, folder, rounds] = &arguments[..] else {
        return Err(io::Error::other("usage: copies FOLDER ROUNDS"));
    };
    let (root, rounds) = (Path::new(folder), rounds.parse::<usize>().map_err(io::Error::other)?);
    let repository = root.join("repository");
    let mut ways = vec![Way::Worktree, Way::Files, Way::Overlay];
    if subvolume(SUBVOLUME_CREATE, root, "repository", None).is_ok() {
        ways.push(Way::Snapshot);
    }
    fill(&repository)?;

    let mut seen = vec![Vec::new(); ways.len()];
    for round in 0..rounds {
        for turn in 0..ways.len() {
            let index = (round + turn) % ways.len();
            // What the last way left behind is not this one's to write.
            run("sync", &[], root)?;
            seen[index].push(ways[index].try_once(&repository, &root.join(format!("copy-{round}-{turn}")))?);
        }
    }
    println!("{:<12}{:>12}{:>12}{:>14}", "ms", "copy", "at worst", "git status");
    for (way, times) in ways.iter().zip(seen) {
        let (mut copy, mut status): (Vec<f64>, Vec<f64>) = times.into_iter().unzip();
        copy.sort_by(f64::total_cmp);
        status.sort_by(f64::total_cmp);
        let middle = rounds / 2;
        println!("{:<12}{:>12.1}{:>12.1}{:>14.1}", way.name(), copy[middle], copy[rounds - 1], status[middle]);
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Way {
    /// What git offers: a second folder that shares the history, with every file written again.
    Worktree,
    /// `cp`, which on btrfs shares the contents and still makes every file.
    Files,
    /// The repository below and an empty folder above, joined by the kernel.
    Overlay,
    /// A second name for the same tree of btrfs.
    Snapshot,
}

impl Way {
    fn name(self) -> &'static str {
        match self {
            Self::Worktree => "worktree",
            Self::Files => "cp",
            Self::Overlay => "overlay",
            Self::Snapshot => "snapshot",
        }
    }

    /// Milliseconds to make the copy, and then for a first `git status` in it.
    fn try_once(self, repository: &Path, copy: &Path) -> io::Result<(f64, f64)> {
        let wrong = |what: String| Err(io::Error::other(format!("{}: {what}", self.name())));
        let start = Instant::now();
        let place = self.make(repository, copy)?;
        let made = start.elapsed().as_secs_f64() * 1000.0;
        let start = Instant::now();
        let status = git(&place, &["status", "--porcelain"])?;
        let looked = start.elapsed().as_secs_f64() * 1000.0;
        let files = git(&place, &["ls-files"])?.lines().count();
        if !status.is_empty() || files != FILES {
            return wrong(format!("{files} files, and git says {status}"));
        }
        fs::write(place.join(ONE_FILE), "changed")?;
        if fs::read(repository.join(ONE_FILE))? == b"changed" {
            return wrong("writing in the copy changed the repository".into());
        }
        self.remove(repository, copy)?;
        Ok((made, looked))
    }

    /// Makes the copy and says where an agent would work.
    fn make(self, repository: &Path, copy: &Path) -> io::Result<PathBuf> {
        let (from, to) = (repository.to_string_lossy(), copy.to_string_lossy());
        match self {
            Self::Worktree => {
                git(repository, &["worktree", "add", "--quiet", "--detach", &to])?;
            }
            Self::Files => {
                run("cp", &["--archive", "--reflink=auto", &from, &to], repository)?;
            }
            Self::Overlay => {
                for folder in ["upper", "work", "merged"] {
                    fs::create_dir_all(copy.join(folder))?;
                }
                let options = format!("lowerdir={from},upperdir={to}/upper,workdir={to}/work");
                run("mount", &["-t", "overlay", "-o", &options, "none", &format!("{to}/merged")], repository)?;
                return Ok(copy.join("merged"));
            }
            Self::Snapshot => {
                let (parent, name) = split(copy);
                subvolume(SNAPSHOT_CREATE, parent, name, Some(&File::open(repository)?))?;
            }
        }
        Ok(copy.to_path_buf())
    }

    fn remove(self, repository: &Path, copy: &Path) -> io::Result<()> {
        match self {
            Self::Worktree => git(repository, &["worktree", "remove", "--force", &copy.to_string_lossy()]).map(drop),
            Self::Files => fs::remove_dir_all(copy),
            Self::Overlay => {
                run("umount", &[&copy.join("merged").to_string_lossy()], repository)?;
                fs::remove_dir_all(copy)
            }
            Self::Snapshot => {
                let (parent, name) = split(copy);
                subvolume(SNAPSHOT_DESTROY, parent, name, None)
            }
        }
    }
}

fn split(path: &Path) -> (&Path, &str) {
    let name = path.file_name().and_then(|name| name.to_str()).expect("this program chose the name");
    (path.parent().expect("a copy lies in a folder"), name)
}

/// Asks btrfs to make or remove the subvolume `name` in `parent`. The three requests take 4,096 bytes, which begin
/// with a descriptor and end with the name: at byte 8, or at byte 56 in the second version of the request.
fn subvolume(request: u32, parent: &Path, name: &str, source: Option<&File>) -> io::Result<()> {
    let mut argument = [0_u8; 4096];
    let descriptor = source.map_or(0, |source| i64::from(source.as_raw_fd()));
    argument[..8].copy_from_slice(&descriptor.to_ne_bytes());
    let at = if request == SNAPSHOT_CREATE { 56 } else { 8 };
    argument[at..at + name.len()].copy_from_slice(name.as_bytes());
    let folder = File::open(parent)?;
    // SAFETY: the kernel reads 4,096 bytes from `argument`, which outlives the call.
    let result = unsafe { libc::ioctl(folder.as_raw_fd(), request as _, argument.as_ptr()) };
    if result < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Fills `repository` with text of many sizes, 5 KB on average, and commits it.
fn fill(repository: &Path) -> io::Result<()> {
    let mut state = 1_u64;
    let mut next = || {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        state >> 33
    };
    for number in 0..FILES {
        let folder = repository.join(format!("folder-{}", number / FILES_IN_A_FOLDER));
        if number % FILES_IN_A_FOLDER == 0 {
            fs::create_dir_all(&folder)?;
        }
        let lines = 1 + next() % 300;
        let text: String = (0..lines).map(|_| format!("line of code {:019}\n", next())).collect();
        fs::write(folder.join(format!("file-{}.txt", number % FILES_IN_A_FOLDER)), text)?;
    }
    git(repository, &["init", "--quiet"])?;
    // After a commit this large, git packs its files in the background, while the copies are being timed.
    git(repository, &["config", "maintenance.auto", "false"])?;
    git(repository, &["add", "."])?;
    let author = ["-c", "user.name=a", "-c", "user.email=a@example.com"];
    git(repository, &[&author[..], &["commit", "--quiet", "--message", "all"]].concat())?;
    // git reads a file again when it changed in the same moment as the index, and nobody copies that soon.
    sleep(Duration::from_secs(2));
    git(repository, &["update-index", "--refresh"])?;
    Ok(())
}

fn git(folder: &Path, arguments: &[&str]) -> io::Result<String> {
    run("git", arguments, folder)
}

fn run(program: &str, arguments: &[&str], folder: &Path) -> io::Result<String> {
    let output = Command::new(program).args(arguments).current_dir(folder).env("HOME", "/tmp").output()?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    Err(io::Error::other(format!("{program} {arguments:?}: {}", String::from_utf8_lossy(&output.stderr))))
}
