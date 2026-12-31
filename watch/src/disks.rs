//! Asks each disk how it is. NVMe and ATA have one command for that, and the rest is not asked: a disk of a virtual
//! machine has nothing to say, and some boxes that make a USB disk out of another one do not survive the question.

use std::fs::{self, File};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::ptr;

use serde::Serialize;

/// What a disk says about itself.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Disk {
    pub name: String,
    pub failing: bool,
    /// How much of what its maker promised was written. It can go over 100, and ATA has no common way to say it.
    pub worn_percent: Option<u8>,
}

/// The disks that answer.
pub fn all() -> Vec<Disk> {
    let mut disks = Vec::new();
    for name in names("/sys/class/nvme") {
        disks.extend(open(&name).and_then(|file| nvme(name, &health_log(&file)?)));
    }
    for name in names("/sys/block") {
        // Only a disk that the driver for ATA speaks to has this name of a maker.
        let vendor = fs::read_to_string(Path::new("/sys/block").join(&name).join("device/vendor")).unwrap_or_default();
        if vendor.trim() == "ATA" {
            disks.extend(open(&name).and_then(|file| ata(name, |command| registers(&file, command))));
        }
    }
    disks
}

fn names(folder: &str) -> Vec<String> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut names: Vec<String> = entries.map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

fn open(name: &str) -> Option<File> {
    File::open(Path::new("/dev").join(name)).ok()
}

/// The log has a byte of warnings first: too little spare room, too hot, not reliable, only for reading, and so on.
/// Heat is not a failure, and `status` has its own line for it. See Get Log Page in the "NVM Express Base
/// Specification".
fn nvme(name: String, log: &[u8; 512]) -> Option<Disk> {
    const TOO_HOT: u8 = 1 << 1;
    Some(Disk { name: format!("/dev/{name}"), failing: log[0] & !TOO_HOT != 0, worn_percent: Some(log[5]) })
}

/// A command of ATA without data, by its number, its feature, and what goes in the middle and high parts of the address.
type Command = [u8; 4];
const POWER_MODE: Command = [0xe5, 0, 0, 0];
const RETURN_STATUS: Command = [0xb0, 0xda, 0x4f, 0xc2];

/// "ATA Command Set": the answer to SMART RETURN STATUS is in the address, which stays or changes to another one.
fn ata(name: String, ask: impl Fn(Command) -> Option<[u8; 3]>) -> Option<Disk> {
    // One that sleeps stays asleep.
    if ask(POWER_MODE)?[0] == 0 {
        return None;
    }
    let failing = match ask(RETURN_STATUS)? {
        [_, 0x4f, 0xc2] => false,
        [_, 0xf4, 0x2c] => true,
        _ => return None,
    };
    Some(Disk { name: format!("/dev/{name}"), failing, worn_percent: None })
}

/// `struct nvme_admin_cmd` of linux/nvme_ioctl.h.
#[repr(C)]
#[derive(Default)]
struct Admin {
    opcode: u8,
    flags: u8,
    reserved: u16,
    namespace: u32,
    words_2_3: [u32; 2],
    metadata: u64,
    data: u64,
    metadata_length: u32,
    data_length: u32,
    words_10_15: [u32; 6],
    timeout_ms: u32,
    result: u32,
}

#[allow(unsafe_code)]
fn health_log(file: &File) -> Option<[u8; 512]> {
    // _IOWR('N', 0x41, struct nvme_admin_cmd)
    const ADMIN: libc::c_ulong = 0xc048_4e41;
    const GET_LOG_PAGE: u8 = 2;
    const HEALTH: u32 = 2;
    let mut log = [0_u8; 512];
    let mut command = Admin {
        opcode: GET_LOG_PAGE,
        namespace: u32::MAX,
        data: log.as_mut_ptr() as u64,
        data_length: 512,
        // The length again, in words of four bytes and one less.
        words_10_15: [HEALTH | (512 / 4 - 1) << 16, 0, 0, 0, 0, 0],
        timeout_ms: 5000,
        ..Admin::default()
    };
    // SAFETY: the kernel reads and writes `command`, and writes 512 bytes to `log`. Both outlive the call.
    let answer = unsafe { libc::ioctl(file.as_raw_fd(), ADMIN as _, &raw mut command) };
    (answer == 0).then_some(log)
}

/// `struct sg_io_hdr` of scsi/sg.h.
#[repr(C)]
struct Scsi {
    interface: i32,
    direction: i32,
    command_length: u8,
    sense_length: u8,
    parts: u16,
    data_length: u32,
    data: *mut u8,
    command: *const u8,
    sense: *mut u8,
    timeout_ms: u32,
    flags: u32,
    number: i32,
    user: *mut u8,
    status: [u8; 4],
    host_and_driver: [u16; 2],
    left: i32,
    duration: u32,
    info: u32,
}

/// Hands a command of ATA to the disk through SCSI, and returns its count and the middle and high parts of its address.
/// "SCSI / ATA Translation": ATA PASS-THROUGH (16), and the ATA Status Return descriptor.
#[allow(unsafe_code)]
fn registers(file: &File, [number, feature, middle, high]: Command) -> Option<[u8; 3]> {
    const SG_IO: libc::c_ulong = 0x2285;
    const NO_DATA: u8 = 3 << 1;
    const ANSWER_ALWAYS: u8 = 1 << 5;
    let command = [0x85, NO_DATA, ANSWER_ALWAYS, 0, feature, 0, 0, 0, 0, 0, middle, 0, high, 0, number, 0];
    let mut sense = [0_u8; 32];
    let mut request = Scsi {
        interface: 'S' as i32,
        direction: -1,
        command_length: 16,
        sense_length: 32,
        parts: 0,
        data_length: 0,
        data: ptr::null_mut(),
        command: command.as_ptr(),
        sense: sense.as_mut_ptr(),
        timeout_ms: 5000,
        flags: 0,
        number: 0,
        user: ptr::null_mut(),
        status: [0; 4],
        host_and_driver: [0; 2],
        left: 0,
        duration: 0,
        info: 0,
    };
    // SAFETY: the kernel reads 16 bytes of `command`, writes up to 32 to `sense`, and reads and writes `request`. All
    // three outlive the call.
    let answer = unsafe { libc::ioctl(file.as_raw_fd(), SG_IO as _, &raw mut request) };
    if answer == 0 { answered(&sense) } else { None }
}

fn answered(sense: &[u8; 32]) -> Option<[u8; 3]> {
    const DESCRIPTORS: u8 = 0x72;
    const FAILED: u8 = 1;
    let about = &sense[8..22];
    (sense[0] & 0x7f == DESCRIPTORS && about[..2] == [9, 12] && about[13] & FAILED == 0)
        .then(|| [about[5], about[9], about[11]])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk(failing: bool, worn_percent: Option<u8>) -> Option<Disk> {
        Some(Disk { name: "/dev/a".into(), failing, worn_percent })
    }

    #[test]
    fn the_kernel_and_we_mean_the_same_structures() {
        assert_eq!((size_of::<Admin>(), size_of::<Scsi>()), (72, 88));
    }

    #[test]
    fn an_nvme_disk_that_is_only_hot_does_not_fail() {
        let mut log = [0; 512];
        log[5] = 3;
        assert_eq!(nvme("a".into(), &log), disk(false, Some(3)));
        log[0] = 0b10;
        assert_eq!(nvme("a".into(), &log), disk(false, Some(3)));
        log[0] = 0b1;
        assert_eq!(nvme("a".into(), &log), disk(true, Some(3)));
    }

    #[test]
    fn an_ata_disk_answers_with_an_address() {
        let says = |power: u8, middle: u8, high: u8| {
            ata("a".into(), move |command| Some(if command == POWER_MODE { [power, 0, 0] } else { [0, middle, high] }))
        };
        assert_eq!(says(0xff, 0x4f, 0xc2), disk(false, None));
        assert_eq!(says(0xff, 0xf4, 0x2c), disk(true, None));
        assert_eq!(says(0xff, 0, 0), None);
        assert_eq!(says(0, 0xf4, 0x2c), None, "it sleeps");
        assert_eq!(ata("a".into(), |_| None), None);
    }

    #[test]
    fn only_an_answer_of_ata_counts() {
        let mut sense = [0; 32];
        sense[0] = 0x72;
        sense[8..22].copy_from_slice(&[9, 12, 0, 0, 0, 1, 0, 0, 0, 0xf4, 0, 0x2c, 0, 0x50]);
        assert_eq!(answered(&sense), Some([1, 0xf4, 0x2c]));
        sense[21] = 0x51;
        assert_eq!(answered(&sense), None, "the disk does not know the command");
        // What a disk of SCSI says to a command of ATA.
        sense[0] = 0x70;
        assert_eq!(answered(&sense), None);
    }
}
