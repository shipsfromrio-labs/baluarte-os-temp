//! What an image has in /run. systemd-nspawn puts an empty folder over it, and some programs count on theirs: MariaDB
//! ends if the folder of its socket is not there, and only its image makes that one.

use std::os::unix::fs::{MetadataExt, lchown, symlink};
use std::path::Path;
use std::{fs, io};

/// Where `baluarte box` shows it, if there is something in it.
const KEPT: &str = "/run/image";

pub fn fill() {
    if Path::new(KEPT).is_dir()
        && let Err(error) = add(Path::new(KEPT), Path::new("/run"))
    {
        eprintln!("hatch: /run is not as the image has it: {error}");
    }
}

/// Adds everything in `from` to `to`, with its owners and rights. What is there already stays as it is.
fn add(from: &Path, to: &Path) -> io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (old, new) = (entry.path(), to.join(entry.file_name()));
        // Neither of these follows a link.
        let (what, there) = (entry.metadata()?, fs::symlink_metadata(&new).ok());
        let kind = what.file_type();
        if let Some(there) = there {
            if kind.is_dir() && there.is_dir() {
                add(&old, &new)?;
            }
            continue;
        }
        if kind.is_symlink() {
            symlink(fs::read_link(&old)?, &new)?;
            lchown(&new, Some(what.uid()), Some(what.gid()))?;
            continue;
        }
        if kind.is_dir() {
            fs::create_dir(&new)?;
            add(&old, &new)?;
        } else if kind.is_file() {
            fs::copy(&old, &new)?;
        } else {
            // A socket or a pipe is of use only to who made it.
            continue;
        }
        lchown(&new, Some(what.uid()), Some(what.gid()))?;
        // After the owner, as a change of that can take rights away.
        fs::set_permissions(&new, what.permissions())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn it_adds_what_is_not_there_and_changes_nothing_else() {
        let place = std::env::temp_dir().join(format!("hatch-seed-{}", std::process::id()));
        let (from, to) = (place.join("from"), place.join("to"));
        fs::create_dir_all(from.join("mysqld/deep")).unwrap();
        fs::create_dir_all(from.join("lock")).unwrap();
        fs::create_dir_all(to.join("lock")).unwrap();
        fs::write(from.join("lock/new"), "of the image").unwrap();
        fs::write(from.join("both"), "of the image").unwrap();
        fs::write(to.join("both"), "of the box").unwrap();
        symlink("/nowhere", from.join("link")).unwrap();
        fs::set_permissions(from.join("mysqld"), Permissions::from_mode(0o1777)).unwrap();

        add(&from, &to).unwrap();
        let mode = |path: &str| fs::symlink_metadata(to.join(path)).unwrap().mode() & 0o7777;
        assert_eq!(mode("mysqld"), 0o1777);
        assert!(to.join("mysqld/deep").is_dir());
        assert_eq!(fs::read_link(to.join("link")).unwrap(), Path::new("/nowhere"));
        assert_eq!(fs::read_to_string(to.join("lock/new")).unwrap(), "of the image");
        assert_eq!(fs::read_to_string(to.join("both")).unwrap(), "of the box");
        fs::remove_dir_all(place).unwrap();
    }
}
