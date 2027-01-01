//! What a `RUN` left is used again for a day, if everything before it is the same: the image, the commands, the files.
//!
//! Each stage has a key, made of all that happened in it. Nothing happens in its box as long as somebody knows what
//! would come out: then the box gets that, and only what comes after it is done.

use std::collections::BTreeMap;

use crate::make::{Boxes, Command, From, Image, Origin, Target};

type Result<T> = std::result::Result<T, String>;

/// Where results wait.
pub trait Shelf: Boxes {
    /// A short name for a long text, and another one for every other text.
    fn sum(&mut self, text: &str) -> Result<String>;
    /// The same for files of the person. When somebody wrote them does not count.
    fn look(&mut self, files: &[String]) -> Result<String>;
    /// Which image this is, as its name can stand for another one tomorrow. Nothing if nobody knows.
    fn digest(&mut self, stage: usize) -> Option<String>;
    fn has(&mut self, key: &str) -> bool;
    /// Says whether it could. Only btrfs keeps many of these in little room.
    fn keep(&mut self, stage: usize, key: &str) -> Result<bool>;
    fn back(&mut self, stage: usize, key: &str) -> Result<()>;
}

pub struct Steps<B> {
    boxes: B,
    stages: BTreeMap<usize, Stage>,
    /// Whether what is there already counts.
    old: bool,
    keeps: bool,
}

#[derive(Default)]
struct Stage {
    /// Nothing if nobody can say what is in it.
    key: Option<String>,
    /// The result that its box gets, unless a later one is known too.
    known: Option<String>,
    /// What comes after that.
    waiting: Vec<Act>,
    /// Whether its box is up to date. From then on everything happens at once.
    live: bool,
}

enum Act {
    Copy(Origin, Vec<String>, Target),
    Write(String, Target),
    Remove(String),
    Folder(String),
}

impl<B: Shelf> Steps<B> {
    pub fn new(boxes: B, old: bool) -> Self {
        Self { boxes, stages: BTreeMap::new(), old, keeps: true }
    }

    fn of(&mut self, stage: usize) -> &mut Stage {
        self.stages.entry(stage).or_default()
    }

    /// The key after one more thing.
    fn next(&mut self, stage: usize, what: &str) -> Result<()> {
        if let Some(key) = self.of(stage).key.take() {
            self.of(stage).key = Some(self.boxes.sum(&format!("{key}\n{what}"))?);
        }
        Ok(())
    }

    fn act(&mut self, stage: usize, act: Act) -> Result<()> {
        if self.of(stage).live {
            return self.perform(stage, act);
        }
        self.of(stage).waiting.push(act);
        Ok(())
    }

    fn perform(&mut self, stage: usize, act: Act) -> Result<()> {
        match act {
            Act::Copy(origin, files, target) => self.boxes.copy(&origin, &files, &target),
            Act::Write(content, target) => self.boxes.write(&content, &target),
            Act::Remove(path) => self.boxes.remove(stage, &path),
            Act::Folder(path) => self.boxes.folder(stage, &path),
        }
    }

    fn catch_up(&mut self, stage: usize) -> Result<()> {
        let of = self.of(stage);
        of.live = true;
        let (known, waiting) = (of.known.take(), std::mem::take(&mut of.waiting));
        if let Some(key) = known {
            self.boxes.back(stage, &key)?;
        }
        // The person sees the line that needed this, and not the one that it is about.
        waiting
            .into_iter()
            .try_for_each(|act| self.perform(stage, act).map_err(|error| format!("a line before this one: {error}")))
    }
}

impl<B: Shelf> Boxes for Steps<B> {
    fn stage(&mut self, number: usize, from: &From) -> Result<Image> {
        let image = self.boxes.stage(number, from)?;
        let key = match from {
            From::Nothing => Some("nothing".to_owned()),
            From::Image(_) => self.boxes.digest(number),
            From::Stage(other) => self.of(*other).key.clone(),
        };
        let live = !self.old || key.is_none();
        self.stages.insert(number, Stage { key, live, ..Stage::default() });
        Ok(image)
    }

    fn run(&mut self, stage: usize, command: &Command) -> Result<()> {
        self.next(stage, &format!("{command:?}"))?;
        let key = self.of(stage).key.clone();
        if !self.of(stage).live {
            if let Some(key) = key.clone().filter(|key| self.boxes.has(key)) {
                self.boxes.say("  this ran less than a day ago, and nothing before it is different");
                let of = self.of(stage);
                of.known = Some(key);
                of.waiting.clear();
                return Ok(());
            }
            self.catch_up(stage)?;
        }
        self.boxes.run(stage, command)?;
        if let Some(key) = key.filter(|_| self.keeps) {
            self.keeps = self.boxes.keep(stage, &key)?;
        }
        Ok(())
    }

    fn copy(&mut self, origin: &Origin, files: &[String], target: &Target) -> Result<()> {
        let into = target.stage;
        let what = match origin {
            Origin::Context if self.of(into).key.is_none() => None,
            Origin::Context => Some(self.boxes.look(files)?),
            Origin::Stage(other) => self.of(*other).key.clone(),
        };
        if let Some(what) = what {
            self.next(into, &format!("copy {what} {files:?} {target:?}"))?;
        } else {
            self.catch_up(into)?;
            self.of(into).key = None;
        }
        self.act(into, Act::Copy(origin.clone(), files.to_vec(), target.clone()))
    }

    fn write(&mut self, content: &str, target: &Target) -> Result<()> {
        self.next(target.stage, &format!("write {content:?} {target:?}"))?;
        self.act(target.stage, Act::Write(content.to_owned(), target.clone()))
    }

    fn remove(&mut self, stage: usize, path: &str) -> Result<()> {
        self.next(stage, &format!("remove {path:?}"))?;
        self.act(stage, Act::Remove(path.to_owned()))
    }

    fn folder(&mut self, stage: usize, path: &str) -> Result<()> {
        self.next(stage, &format!("folder {path:?}"))?;
        self.act(stage, Act::Folder(path.to_owned()))
    }

    fn done(&mut self, stage: usize) -> Result<()> {
        self.catch_up(stage)?;
        self.boxes.done(stage)
    }

    fn say(&mut self, text: &str) {
        self.boxes.say(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file;
    use crate::make::{Wish, make};

    /// Writes down what happens in the boxes. What was kept stays from one file to the next.
    #[derive(Default)]
    struct Notes {
        done: Vec<String>,
        kept: Vec<String>,
        files: String,
        digest: Option<String>,
        full: bool,
    }

    impl Boxes for &mut Notes {
        fn stage(&mut self, number: usize, _: &From) -> Result<Image> {
            self.done.push(format!("{number} stage"));
            Ok(Image::default())
        }
        fn run(&mut self, stage: usize, command: &Command) -> Result<()> {
            let last = command.words.last().unwrap();
            self.done.push(format!("{stage} run {last}"));
            if last == "bad" { Err("it ended with 1".into()) } else { Ok(()) }
        }
        fn copy(&mut self, _: &Origin, files: &[String], target: &Target) -> Result<()> {
            self.done.push(format!("{} copy {}", target.stage, files.concat()));
            if files.concat() == "gone" { Err("there is no gone".into()) } else { Ok(()) }
        }
        fn write(&mut self, content: &str, target: &Target) -> Result<()> {
            self.done.push(format!("{} write {}", target.stage, content.trim_end()));
            Ok(())
        }
        fn remove(&mut self, stage: usize, _: &str) -> Result<()> {
            self.done.push(format!("{stage} remove"));
            Ok(())
        }
        fn folder(&mut self, stage: usize, path: &str) -> Result<()> {
            self.done.push(format!("{stage} folder {path}"));
            Ok(())
        }
        fn done(&mut self, stage: usize) -> Result<()> {
            self.done.push(format!("{stage} done"));
            Ok(())
        }
        fn say(&mut self, _: &str) {}
    }

    impl Shelf for &mut Notes {
        fn sum(&mut self, text: &str) -> Result<String> {
            Ok(text.replace('\n', "|"))
        }
        fn look(&mut self, _: &[String]) -> Result<String> {
            Ok(self.files.clone())
        }
        fn digest(&mut self, _: usize) -> Option<String> {
            self.digest.clone()
        }
        fn has(&mut self, key: &str) -> bool {
            self.kept.iter().any(|kept| kept == key)
        }
        fn keep(&mut self, _: usize, key: &str) -> Result<bool> {
            if !self.full {
                self.kept.push(key.to_owned());
            }
            Ok(!self.full)
        }
        fn back(&mut self, stage: usize, key: &str) -> Result<()> {
            assert!(self.kept.iter().any(|kept| kept == key));
            self.done.push(format!("{stage} back"));
            Ok(())
        }
    }

    fn follow(notes: &mut Notes, content: &str, old: bool) -> Result<String> {
        notes.done.clear();
        make(&file::read(content)?, &Wish::default(), &mut Steps::new(&mut *notes, old))?;
        Ok(notes.done.join(", "))
    }

    fn notes() -> Notes {
        Notes { digest: Some("sha256:1".into()), files: "a".into(), ..Notes::default() }
    }

    const FILE: &str = "FROM x\nWORKDIR /a\nRUN one\nCOPY text .\nRUN two\nCOPY <<END /b\nc\nEND\n";
    const ALL: &str = "0 stage, 0 folder /a, 0 run one, 0 copy text, 0 run two, 0 write c, 0 done";

    #[test]
    fn what_is_the_same_does_not_happen_again() {
        let notes = &mut notes();
        assert_eq!(follow(notes, FILE, true).unwrap(), ALL);
        assert_eq!(follow(notes, FILE, true).unwrap(), "0 stage, 0 back, 0 write c, 0 done");
        assert_eq!(follow(notes, FILE, false).unwrap(), ALL);
    }

    #[test]
    fn what_is_different_happens_with_all_after_it() {
        let notes = &mut notes();
        follow(notes, FILE, true).unwrap();
        notes.files = "b".into();
        let wanted = "0 stage, 0 back, 0 copy text, 0 run two, 0 write c, 0 done";
        assert_eq!(follow(notes, FILE, true).unwrap(), wanted);
        assert_eq!(follow(notes, &FILE.replace("/a", "/z"), true).unwrap(), ALL.replace("/a", "/z"));
        assert_eq!(follow(notes, &FILE.replace("RUN one", "ENV A=b\nRUN one"), true).unwrap(), ALL);
        notes.digest = Some("sha256:2".into());
        assert_eq!(follow(notes, FILE, true).unwrap(), ALL);
    }

    #[test]
    fn a_stage_knows_what_the_others_gave() {
        let file = "FROM x AS one\nCOPY text /\nRUN make\nFROM scratch\nCOPY --from=one /a /\nRUN last\n";
        let notes = &mut notes();
        let all = "0 stage, 0 copy text, 0 run make, 0 done, 1 stage, 1 copy /a, 1 run last, 1 done";
        assert_eq!(follow(notes, file, true).unwrap(), all);
        assert_eq!(follow(notes, file, true).unwrap(), "0 stage, 0 back, 0 done, 1 stage, 1 back, 1 done");
        notes.files = "b".into();
        assert_eq!(follow(notes, file, true).unwrap(), all);
    }

    #[test]
    fn what_nobody_can_name_is_not_kept() {
        let notes = &mut Notes::default();
        assert_eq!(follow(notes, FILE, true).unwrap(), ALL);
        let file = "FROM x AS one\nRUN make\nFROM scratch\nRUN first\nCOPY --from=one /a /\nRUN last\n";
        for wanted in ["1 stage, 1 run first, 1 copy /a, 1 run last", "1 stage, 1 back, 1 copy /a, 1 run last"] {
            assert!(follow(notes, file, true).unwrap().contains(wanted), "{:?}", notes.done);
        }
        // Only the first one of the second stage.
        assert_eq!(notes.kept.len(), 1);
    }

    #[test]
    fn a_step_that_failed_is_not_kept() {
        let notes = &mut notes();
        for _ in 0..2 {
            let error = follow(notes, "FROM x\nRUN good\nRUN bad\n", true).unwrap_err();
            assert!(error.contains("line 3, RUN: it ended with 1"), "{error}");
        }
        assert_eq!((notes.kept.len(), notes.done.join(", ")), (1, "0 stage, 0 back, 0 run bad".into()));
        let error = follow(notes, "FROM x\nCOPY --from=y gone /\nRUN a\n", true).unwrap_err();
        assert!(error.contains("line 3, RUN: a line before this one: there is no gone"), "{error}");
    }

    #[test]
    fn a_disk_that_keeps_nothing_is_asked_once() {
        let notes = &mut Notes { full: true, ..notes() };
        for _ in 0..2 {
            assert_eq!(follow(notes, FILE, true).unwrap(), ALL);
        }
        assert!(notes.kept.is_empty());
    }
}
