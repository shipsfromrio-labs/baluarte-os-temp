//! Reads YAML into a tree of texts. What a text means, a number or a yes, is up to whoever asks for it: so a version
//! 1.10 stays that, and a port 0080 is no other number.

use saphyr_parser::{Event, Parser, ScalarStyle};

/// More than any file that a person wrote. An alias is a copy here, and a few of them could ask for all of the memory.
const NODES: usize = 100_000;
const DEPTH: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Nothing,
    Text(String),
    List(Vec<Node>),
    Map(Vec<(String, Node)>),
}

impl Node {
    pub fn get(&self, name: &str) -> &Node {
        let Node::Map(entries) = self else { return &Node::Nothing };
        entries.iter().find(|(key, _)| key == name).map_or(&Node::Nothing, |(_, node)| node)
    }

    fn size(&self) -> usize {
        1 + match self {
            Node::Nothing | Node::Text(_) => 0,
            Node::List(nodes) => nodes.iter().map(Node::size).sum(),
            Node::Map(entries) => entries.iter().map(|(_, node)| node.size()).sum(),
        }
    }
}

/// A list or a map that has not ended yet, with the number of its anchor.
enum Open {
    List(usize, Vec<Node>),
    Map(usize, Vec<(String, Node)>, Option<String>),
}

pub fn read(text: &str) -> Result<Node, String> {
    let mut open: Vec<Open> = Vec::new();
    let mut anchors: Vec<(usize, Node)> = Vec::new();
    let mut result = None;
    let mut nodes = 0;
    for event in Parser::new_from_str(text) {
        let (event, place) = event.map_err(|error| error.to_string())?;
        let wrong = |what: &str| Err(format!("line {}: {what}", place.start.line()));
        let (node, anchor) = match event {
            Event::Scalar(text, style, anchor, _) => {
                let nothing = style == ScalarStyle::Plain && matches!(&*text, "" | "~" | "null" | "Null" | "NULL");
                (if nothing { Node::Nothing } else { Node::Text(text.into_owned()) }, anchor)
            }
            Event::Alias(wanted) => match anchors.iter().rev().find(|(anchor, _)| *anchor == wanted) {
                Some((_, node)) => (node.clone(), 0),
                None => return wrong("this leads to itself"),
            },
            Event::SequenceStart(anchor, _) => {
                open.push(Open::List(anchor, Vec::new()));
                if open.len() > DEPTH {
                    return wrong("this is too deep");
                }
                continue;
            }
            Event::MappingStart(anchor, _) => {
                open.push(Open::Map(anchor, Vec::new(), None));
                if open.len() > DEPTH {
                    return wrong("this is too deep");
                }
                continue;
            }
            Event::SequenceEnd | Event::MappingEnd => match open.pop() {
                Some(Open::List(anchor, nodes)) => (Node::List(nodes), anchor),
                Some(Open::Map(anchor, entries, _)) => match merge(entries) {
                    Ok(entries) => (Node::Map(entries), anchor),
                    Err(what) => return wrong(&what),
                },
                None => return wrong("this ends nothing"),
            },
            Event::DocumentStart(_) if result.is_some() => return wrong("there is more than one document"),
            _ => continue,
        };
        nodes += node.size();
        if nodes > NODES {
            return wrong("this file is too large");
        }
        if anchor != 0 {
            anchors.push((anchor, node.clone()));
        }
        match open.last_mut() {
            None => result = Some(node),
            Some(Open::List(_, nodes)) => nodes.push(node),
            Some(Open::Map(_, entries, key)) => match (key.take(), node) {
                (Some(name), node) => entries.push((name, node)),
                (None, Node::Text(name)) if name == "<<" || entries.iter().all(|(key, _)| *key != name) => {
                    *key = Some(name);
                }
                (None, Node::Text(name)) => return wrong(&format!("{name} is there twice")),
                (None, _) => return wrong("this is no name"),
            },
        }
    }
    Ok(result.unwrap_or(Node::Nothing))
}

/// Puts what `<<` names behind what is written there. The first one that says something about a name counts.
fn merge(entries: Vec<(String, Node)>) -> Result<Vec<(String, Node)>, String> {
    let (more, mut entries): (Vec<_>, Vec<_>) = entries.into_iter().partition(|(name, _)| name == "<<");
    let more = more.into_iter().flat_map(|(_, node)| match node {
        Node::List(nodes) => nodes,
        node => vec![node],
    });
    for node in more {
        let Node::Map(new) = node else { return Err("<< wants a map".into()) };
        for (name, node) in new {
            if entries.iter().all(|(key, _)| *key != name) {
                entries.push((name, node));
            }
        }
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Node {
        Node::Text(text.into())
    }

    #[test]
    fn texts_stay_as_they_were_written() {
        let node = read("a: 1.10\nb: 0080\nc: yes\nd: null\ne: 'null'\nf:\ng: |\n  one\n  two\n").unwrap();
        for (name, wanted) in [("a", "1.10"), ("b", "0080"), ("c", "yes"), ("e", "null"), ("g", "one\ntwo\n")] {
            assert_eq!(*node.get(name), text(wanted));
        }
        assert_eq!((node.get("d"), node.get("f"), node.get("h")), (&Node::Nothing, &Node::Nothing, &Node::Nothing));
        assert_eq!(read("").unwrap(), Node::Nothing);
    }

    #[test]
    fn what_was_said_once_can_be_used_again() {
        let node = read("x: &x {a: 1, b: 2}\ny: {<<: *x, b: 3}\nz: {<<: [*x, {c: 4, a: 5}]}\nw: *x\n").unwrap();
        assert_eq!((node.get("y").get("a"), node.get("y").get("b")), (&text("1"), &text("3")));
        assert_eq!((node.get("z").get("a"), node.get("z").get("c")), (&text("1"), &text("4")));
        assert_eq!(node.get("w"), node.get("x"));
    }

    #[test]
    fn a_broken_file_is_refused() {
        for file in ["a: 1\na: 2", "a: [1", "a: {<<: 1}", "a: 1\n---\nb: 2", "[1]: 2", "a: *b"] {
            assert!(read(file).is_err(), "{file}");
        }
        assert!(read("a: 1\nb: 2\na: 3").unwrap_err().starts_with("line 3"));
    }

    #[test]
    fn a_small_file_does_not_become_a_large_one() {
        let mut file = String::from("a0: &a0 [1, 2, 3, 4, 5, 6, 7, 8, 9]\n");
        for number in 1..20 {
            let before = format!("*a{}, ", number - 1).repeat(9);
            file += &format!("a{number}: &a{number} [{before}]\n");
        }
        assert!(read(&file).unwrap_err().contains("too large"));
        assert!(read(&"[".repeat(100_000)).is_err());
    }
}
