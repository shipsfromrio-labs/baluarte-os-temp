//! The Rust twin of `proofs/slot`: which system starts after an update that was interrupted.
//!
//! Like the original it is a model that checks the design, and the image does not run it. It reads the same cases
//! and must print the same lines; `proofs/slot/compare.py` runs both. It has no proof.

use std::cmp::Reverse;
use std::io::{self, BufRead, Write};

#[derive(Clone, Copy, PartialEq)]
enum File {
    Absent,
    /// The name is there, and the contents are not, or not all of them.
    Damaged,
    Whole,
}
use File::{Absent, Damaged, Whole};

#[derive(Clone)]
struct Disk {
    /// The version that proved itself. No step touches its slot.
    kept: u64,
    kept_whole: bool,
    /// The version that the other slot is for, and which of its two partitions are complete.
    idle: u64,
    hashes: bool,
    system: bool,
    /// The entry of the version that was in the other slot before.
    stale: bool,
    stale_version: u64,
    stale_spent: bool,
    /// The kernel image of `idle` under its three names; see `proofs/slot/src/main.rt`.
    pending: File,
    named: File,
    counted: bool,
    left: u64,
    short: bool,
}

struct Entry {
    version: u64,
    spent: bool,
    intact: bool,
}

impl Disk {
    fn parse(fields: &[u64]) -> Disk {
        let file = |number| [Absent, Damaged, Whole][usize::min(number as usize, 2)];
        Disk {
            kept: fields[0],
            kept_whole: fields[1] == 1,
            idle: fields[2],
            hashes: fields[3] == 1,
            system: fields[4] == 1,
            stale: fields[5] == 1,
            stale_version: fields[6],
            stale_spent: fields[7] == 1,
            pending: file(fields[8]),
            named: file(fields[9]),
            counted: fields[10] == 1,
            left: fields[11],
            short: fields[12] == 1,
        }
    }

    fn idle_whole(&self) -> bool {
        self.hashes && self.system
    }

    /// The first entry of the menu, in the order of systemd-boot.
    fn pick(&self) -> Entry {
        let mut menu = vec![Entry { version: self.kept, spent: false, intact: self.kept_whole }];
        if self.stale {
            let intact = self.idle_whole() && self.idle == self.stale_version;
            menu.push(Entry { version: self.stale_version, spent: self.stale_spent, intact });
        }
        if self.named == Whole {
            let spent = self.counted && self.left == 0;
            menu.push(Entry { version: self.idle, spent, intact: self.idle_whole() });
        }
        if self.short {
            menu.push(Entry { version: self.idle, spent: false, intact: self.idle_whole() });
        }
        menu.sort_by_key(|entry| (entry.spent, Reverse(entry.version)));
        menu.swap_remove(0)
    }

    fn uncount(&mut self) {
        self.counted = false;
        self.left = 0;
    }

    /// A step whose time has not come changes nothing.
    fn step(&mut self, code: u64, version: u64) {
        match code {
            0 => {
                self.stale = false;
                self.named = Absent;
                self.uncount();
            }
            1 => self.erase(version),
            2 => self.hashes = true,
            3 => self.system = true,
            4 if self.pending == Absent => self.pending = Damaged,
            5 if self.idle_whole() => self.pending = Whole,
            6..=8 if self.pending == Whole && !self.stale => {
                self.pending = if code == 8 { Whole } else { Absent };
                self.named = if code == 7 { Damaged } else { Whole };
                self.short = code == 7;
                self.counted = true;
                self.left = 3;
            }
            9 | 10 if self.named == Whole && self.counted && self.left > 0 => {
                if code == 9 {
                    self.left -= 1;
                } else {
                    self.halfway();
                }
            }
            11 | 12 if self.can_keep() => {
                if code == 11 {
                    self.keep();
                } else {
                    self.halfway();
                }
            }
            13 => self.repair(),
            _ => {}
        }
    }

    /// The power goes while a file gets another name.
    fn halfway(&mut self) {
        self.named = Damaged;
        self.short = true;
    }

    fn erase(&mut self, version: u64) {
        let mut next = self.clone();
        if next.named == Whole && !next.stale {
            next.stale = true;
            next.stale_version = next.idle;
            next.stale_spent = next.counted && next.left == 0;
            next.named = Absent;
            next.uncount();
        }
        let leads_there = next.stale && !next.stale_spent && next.stale_version >= next.kept;
        if next.pending == Absent && next.named == Absent && !next.short && !leads_there {
            next.idle = version;
            next.hashes = false;
            next.system = false;
            *self = next;
        }
    }

    fn can_keep(&self) -> bool {
        self.named == Whole && self.pending == Absent && !self.stale && !self.short && self.idle > self.kept
    }

    /// The slots change places.
    fn keep(&mut self) {
        let old = self.clone();
        self.kept = old.idle;
        self.kept_whole = old.idle_whole();
        self.idle = old.kept;
        self.hashes = old.kept_whole;
        self.system = old.kept_whole;
        self.stale = true;
        self.stale_version = old.kept;
        self.stale_spent = false;
        self.named = Absent;
        self.uncount();
    }

    fn repair(&mut self) {
        self.pending = Absent;
        if self.short && self.idle > self.kept {
            self.named = Whole;
            self.uncount();
        } else if self.named == Damaged {
            self.named = Absent;
        }
        self.short = false;
    }

    fn show(&self, out: &mut impl Write) -> io::Result<()> {
        write!(out, "{} {} {} ", self.kept, self.kept_whole as u8, self.idle)?;
        write!(out, "{} {} {} ", self.hashes as u8, self.system as u8, self.stale as u8)?;
        write!(out, "{} {} ", self.stale_version, self.stale_spent as u8)?;
        write!(out, "{} {} {} ", self.pending as u8, self.named as u8, self.counted as u8)?;
        let entry = self.pick();
        write!(out, "{} {} ", self.left, self.short as u8)?;
        writeln!(out, "{} {} {}", entry.version, entry.spent as u8, entry.intact as u8)
    }
}

fn main() -> io::Result<()> {
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let numbers: Vec<u64> = line?.split_whitespace().map(|word| word.parse().expect("a number")).collect();
        let (fields, events) = numbers.split_at(13);
        let mut disk = Disk::parse(fields);
        disk.show(&mut out)?;
        for &[code, version] in events.as_chunks::<2>().0 {
            disk.step(code, version);
            disk.show(&mut out)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRESH: [u64; 13] = [5, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

    fn starts_after(events: &[(u64, u64)]) -> u64 {
        let mut disk = Disk::parse(&FRESH);
        for &(code, version) in events {
            disk.step(code, version);
            assert!(disk.pick().intact);
        }
        disk.pick().version
    }

    #[test]
    fn an_update_starts_once_its_kernel_has_a_name() {
        assert_eq!(starts_after(&[(1, 6), (2, 0), (3, 0), (4, 0), (5, 0)]), 5);
        assert_eq!(starts_after(&[(1, 6), (2, 0), (3, 0), (4, 0), (5, 0), (6, 0)]), 6);
    }

    #[test]
    fn after_three_attempts_the_old_version_is_back() {
        assert_eq!(starts_after(&[(1, 6), (2, 0), (3, 0), (5, 0), (6, 0), (9, 0), (9, 0)]), 6);
        assert_eq!(starts_after(&[(1, 6), (2, 0), (3, 0), (5, 0), (6, 0), (9, 0), (9, 0), (9, 0)]), 5);
    }

    /// Without the counter in its name the new version is on no trial any more.
    #[test]
    fn a_cut_during_a_rename_ends_the_trial() {
        assert_eq!(starts_after(&[(1, 6), (2, 0), (3, 0), (5, 0), (7, 0), (9, 0), (9, 0), (9, 0)]), 6);
    }
}
