//! Who the users of a box are. `bake` reads this file too.

use std::fs;

/// Somebody in the box.
#[derive(Debug, PartialEq, Eq)]
pub struct User {
    pub id: u32,
    pub group: u32,
    pub home: String,
}

/// Who `name`, `number`, `name:group` and so on is, from the files of the box.
pub fn user(wanted: &str) -> Option<User> {
    let read = |file: &str| fs::read_to_string(file).unwrap_or_default();
    find(wanted, &read("/etc/passwd"), &read("/etc/group"))
}

fn find(wanted: &str, users: &str, groups: &str) -> Option<User> {
    let (name, group) = wanted.split_once(':').map_or((wanted, None), |(name, group)| (name, Some(group)));
    let name = if name.is_empty() { "0" } else { name };
    // The name is first in both files, and the number third.
    let line = |file: &str, wanted: &str| -> Option<Vec<String>> {
        let mut lines = file.lines().map(|line| line.split(':').map(str::to_owned).collect::<Vec<_>>());
        lines.find(|fields| fields.len() > 2 && (fields[0] == wanted || fields[2] == wanted))
    };
    let known = line(users, name);
    let field = |number: usize| known.as_ref()?.get(number).cloned();
    let id = field(2).unwrap_or_else(|| name.to_owned()).parse().ok()?;
    let group = match group {
        Some(group) => line(groups, group).map_or_else(|| group.to_owned(), |fields| fields[2].clone()).parse().ok()?,
        None => field(3).and_then(|group| group.parse().ok()).unwrap_or(0),
    };
    Some(User { id, group, home: field(5).filter(|home| !home.is_empty()).unwrap_or_else(|| "/".into()) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_user_has_a_name_or_a_number() {
        let users = "root:x:0:0:root:/root:/bin/sh\nweb:x:101:102:web:/var/web:/bin/false\n";
        let groups = "root:x:0:\nweb:x:102:\nmail:x:8:web\n";
        let user = |id, group, home: &str| Some(User { id, group, home: home.into() });
        assert_eq!(find("", users, groups), user(0, 0, "/root"));
        assert_eq!(find("web", users, groups), user(101, 102, "/var/web"));
        assert_eq!(find("101:mail", users, groups), user(101, 8, "/var/web"));
        assert_eq!(find("65532:65533", users, groups), user(65532, 65533, "/"));
        assert_eq!(find("65532", "", ""), user(65532, 0, "/"));
        assert_eq!(find("nobody-here", users, groups), None);
        assert_eq!(find("web:nothing", users, groups), None);
    }
}
