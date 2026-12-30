//! What one command may do. Everything a policy leaves out is denied.

use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Policy {
    /// Files and folders that may be read.
    pub read: Vec<PathBuf>,
    /// Files and folders that may be read and changed.
    pub write: Vec<PathBuf>,
    /// Files and folders inside `write` that stay as they are. What a program outside will run or obey belongs here,
    /// such as the `.git` of a repository: all of it, since other files there can name other hooks. Each must exist,
    /// and holds until somebody outside replaces it.
    pub keep: Vec<PathBuf>,
    /// Files and folders that may be read and whose programs may run.
    pub execute: Vec<PathBuf>,
    /// Ports the command may connect to, on the host's network. With none, it has a network of its own
    /// where only loopback exists.
    pub connect: Vec<u16>,
    /// Variables passed on from the environment. The rest is dropped, since secrets often live there.
    pub env: Vec<String>,
    /// The user and group the command runs as. Required when `cell` runs as root, ignored otherwise.
    pub uid: Option<u32>,
    pub gid: Option<u32>,
    pub timeout_ms: Option<u64>,
    /// These two need `--cgroup`.
    pub memory_mib: Option<u64>,
    pub processes: Option<u32>,
}

impl Policy {
    pub fn parse(text: &str) -> Result<Self, String> {
        let policy: Self = toml::from_str(text).map_err(|error| error.to_string())?;
        for path in policy.read.iter().chain(&policy.write).chain(&policy.keep).chain(&policy.execute) {
            let plain = path.components().all(|part| matches!(part, Component::RootDir | Component::Normal(_)));
            if !path.is_absolute() || !plain {
                return Err(format!("{}: a path must be absolute and have no `..`", path.display()));
            }
        }
        // Nothing can hold a folder in place when the policy also lets the command change it as a whole.
        let inside = |path: &PathBuf| policy.write.iter().any(|folder| path.starts_with(folder) && path != folder);
        if let Some(path) = policy.keep.iter().find(|path| !inside(path) || policy.write.contains(path)) {
            return Err(format!("{}: `keep` is for what is inside a folder of `write`", path.display()));
        }
        Ok(policy)
    }

    /// What must become a mount of its own for `keep` to hold, from the outside in: each folder on the way too, since
    /// whoever renames one of those can put another in its place.
    pub fn held(&self) -> Vec<&Path> {
        let changes = |path: &&Path| self.write.iter().any(|folder| path.starts_with(folder) && path != folder);
        let mut held: Vec<&Path> = self.keep.iter().flat_map(|path| path.ancestors().filter(changes)).collect();
        held.sort();
        held.dedup();
        held
    }

    pub fn needs_cgroup(&self) -> bool {
        self.memory_mib.is_some() || self.processes.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_a_misspelled_key() {
        assert!(Policy::parse("raed = ['/usr']").is_err());
    }

    #[test]
    fn refuses_paths_that_can_move() {
        assert!(Policy::parse("read = ['usr']").is_err());
        assert!(Policy::parse("write = ['/work/../etc']").is_err());
        assert!(Policy::parse("write = ['/work']").is_ok());
    }

    #[test]
    fn keeps_only_what_is_inside_a_folder_it_may_change() {
        assert!(Policy::parse("write = ['/work']\nkeep = ['/work/a/hooks']").is_ok());
        for keep in ["/work", "/other/hooks", "/work-too/hooks", "/work/../hooks"] {
            assert!(Policy::parse(&format!("write = ['/work']\nkeep = ['{keep}']")).is_err(), "{keep}");
        }
        assert!(Policy::parse("write = ['/work', '/work/a']\nkeep = ['/work/a']").is_err());
    }

    #[test]
    fn holds_every_folder_on_the_way() {
        let policy = Policy::parse("write = ['/work']\nkeep = ['/work/a/git/hooks', '/work/a/git/config']").unwrap();
        let held = ["/work/a", "/work/a/git", "/work/a/git/config", "/work/a/git/hooks"];
        assert_eq!(policy.held(), held.map(Path::new));
    }

    #[test]
    fn an_empty_policy_grants_nothing() {
        let policy = Policy::parse("").unwrap();
        assert!(policy.read.is_empty() && policy.write.is_empty() && policy.execute.is_empty());
        assert!(policy.connect.is_empty() && policy.env.is_empty());
    }
}
