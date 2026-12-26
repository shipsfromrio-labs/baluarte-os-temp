//! What one command may do. Everything a policy leaves out is denied.

use std::path::{Component, PathBuf};

use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Policy {
    /// Files and folders that may be read.
    pub read: Vec<PathBuf>,
    /// Files and folders that may be read and changed.
    pub write: Vec<PathBuf>,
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
        for path in policy.read.iter().chain(&policy.write).chain(&policy.execute) {
            let plain = path.components().all(|part| matches!(part, Component::RootDir | Component::Normal(_)));
            if !path.is_absolute() || !plain {
                return Err(format!("{}: a path must be absolute and have no `..`", path.display()));
            }
        }
        Ok(policy)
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
    fn an_empty_policy_grants_nothing() {
        let policy = Policy::parse("").unwrap();
        assert!(policy.read.is_empty() && policy.write.is_empty() && policy.execute.is_empty());
        assert!(policy.connect.is_empty() && policy.env.is_empty());
    }
}
