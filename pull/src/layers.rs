//! Opens the layers of an image, and puts them together.
//!
//! A layer that came from a stranger can hold a link to a folder outside, and the next one a file "in" that folder. Tar
//! looks for this within one file and not between two. So each layer gets a folder of its own, and overlayfs of the
//! kernel joins them. It has the same idea of what a later layer hides, and never follows a link while it does.

use std::ffi::{CString, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::{fs, io};

/// As many as the kernel joins.
const MOST: usize = 500;

/// Makes the lowest layer, which is empty: overlayfs wants two, and an image can have one.
pub fn prepare(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder.join("layers/empty"))?;
    fs::create_dir(folder.join("joined"))?;
    fs::create_dir(folder.join("tree"))
}

pub fn open(folder: &Path, number: usize, file: &Path) -> io::Result<()> {
    let layer = folder.join("layers").join(number.to_string());
    fs::create_dir(&layer)?;
    // zstd opens gzip too, and lets a plain tar file through. The box gets its devices from systemd-nspawn.
    let mut unpack = Command::new("zstd").arg("-dcf").arg(file).stdout(Stdio::piped()).spawn()?;
    let mut tar = Command::new("tar");
    tar.args(["--extract", "--numeric-owner", "--same-permissions", "--anchored", "--exclude=dev/*"]);
    tar.args(["--exclude=./dev/*", "--directory"]).arg(&layer);
    let packed = unpack.stdout.take().map_or_else(Stdio::null, Stdio::from);
    let opened = tar.stdin(packed).status()?.success();
    if !unpack.wait()?.success() || !opened {
        return Err(io::Error::other(format!("part {} does not open", number + 1)));
    }
    translate(&layer)
}

/// In a layer, `.wh.name` hides `name` of the layers below, and `.wh..wh..opq` all that they have in its folder. The
/// kernel has other marks for the same: a device with the number 0, and an attribute of the folder.
fn translate(folder: &Path) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            translate(&entry.path())?;
            continue;
        }
        let name = entry.file_name();
        let Some(hidden) = name.as_bytes().strip_prefix(b".wh.") else { continue };
        fs::remove_file(entry.path())?;
        if hidden == b".wh..opq" {
            hide_all(folder)?;
        } else if !hidden.starts_with(b".wh.") && !matches!(hidden, b"" | b"." | b"..") {
            let hidden = folder.join(OsStr::from_bytes(hidden));
            match fs::symlink_metadata(&hidden) {
                Ok(there) if there.is_dir() => hide_all(&hidden)?,
                Ok(_) => {}
                Err(_) => hide(&hidden)?,
            }
        }
    }
    Ok(())
}

fn hide(path: &Path) -> io::Result<()> {
    let path = CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: the text ends with a zero byte and outlives the call.
    check(unsafe { libc::mknod(path.as_ptr(), libc::S_IFCHR, 0) })
}

fn hide_all(folder: &Path) -> io::Result<()> {
    let folder = CString::new(folder.as_os_str().as_bytes())?;
    // SAFETY: both texts end with a zero byte, the value is one byte long, and all outlive the call.
    check(unsafe { libc::lsetxattr(folder.as_ptr(), c"trusted.overlay.opaque".as_ptr(), b"y".as_ptr().cast(), 1, 0) })
}

fn check(result: libc::c_int) -> io::Result<()> {
    if result == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// Copies what the layers are together into `tree`, and removes them.
pub fn join(folder: &Path, count: usize) -> io::Result<()> {
    if count > MOST {
        return Err(io::Error::other("the image has too many parts"));
    }
    // The last one is on top, and the mount ends with the shell. Short names, as all of them have to fit into a page.
    let layers: String = (0..count).rev().map(|number| format!("{number}:")).collect();
    let script = r#"cd layers && mount -t overlay overlay -o "ro,nodev,nosuid,lowerdir=$1empty" ../joined &&
        exec cp --archive ../joined/. ../tree"#;
    let mut shell = Command::new("unshare");
    shell.args(["--mount", "/bin/sh", "-c", script, "sh", &layers]).current_dir(folder);
    if !shell.status()?.success() {
        return Err(io::Error::other("the parts of the image do not fit together"));
    }
    fs::remove_dir_all(folder.join("layers"))?;
    // Some images are one program and nothing else, and systemd-nspawn wants to see a system.
    for name in ["usr", "etc"] {
        match fs::create_dir(folder.join("tree").join(name)) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The marks themselves need root, and image/test_machine_programs.py looks at them.
    #[test]
    fn a_mark_about_what_is_there_only_goes_away() {
        let folder = std::env::temp_dir().join(format!("layers-{}", std::process::id()));
        fs::create_dir_all(folder.join("etc")).unwrap();
        for name in ["etc/a", "etc/.wh.a", "etc/.wh..", "etc/.wh...", "etc/.wh..wh.plnk", "etc/b.wh.c"] {
            fs::write(folder.join(name), "").unwrap();
        }
        translate(&folder).unwrap();
        let mut left: Vec<_> = fs::read_dir(folder.join("etc")).unwrap().map(|e| e.unwrap().file_name()).collect();
        left.sort();
        assert_eq!(left, ["a", "b.wh.c"]);
        fs::remove_dir_all(folder).unwrap();
    }
}
