//! How worn the flash is that holds the data of the node.
//!
//! Only an eMMC says it to a process like the node, and only on Linux: in files that everybody may read, without a tool and
//! without rights of an administrator.
//!
//! # Which device
//!
//! The one with the file of the store. The number of its file system leads to the folder of the device in `/sys/dev/block`
//! (`Documentation/ABI/testing/sysfs-dev` in the source of Linux). That of a partition lies in the folder of its device. The
//! node looks this up until it has found it, and never again, because the store stays open.
//!
//! These have no figures:
//!
//! - An NVMe drive has a health log of its own, but Linux gives it only to a process with administrative rights.
//! - An SD card and every other device say nothing that the node knows.
//! - An encrypted volume, one of a volume manager and the like are devices of their own. The node does not look for what lies
//!   below, also when that is an eMMC.
//! - The boot and general purpose partitions of an eMMC (`mmcblk0boot0`, `mmcblk0gp0`) are devices below that of the eMMC, and
//!   the node looks for its files in the wrong place then. It says that it could not read them.
//! - Some file systems have a number of their own that belongs to no device, such as btrfs and those of a container. Nobody
//!   can tell the device then.
//!
//! # What the figures are
//!
//! The file `type` says whether the device is an eMMC. Two more print bytes of its extended CSD register, in which an eMMC
//! describes itself: `life_time` has the two estimates of the used life, and `pre_eol_info` says how many of the spare blocks
//! are left. **Linux reads that register when it sets the device up, which is at the boot, and the files show that copy**
//! (`mmc_init_card` in `drivers/mmc/core/mmc.c`). So the figures are as old as the boot, however often the node looks, and each
//! reading says so. If Linux has set the device up again since, they are younger than that, never older.
//!
//! In that register 0 means that the device does not define the value. So 0 is never "no wear" here.
//!
//! # The flag
//!
//! It is up from the first look that finds the device [near its end](Wear::is_near_its_end) until the node ends. When a later
//! look cannot read a file, because the process has too many open for example, the figures are unknown and the flag stays.
//! When it hangs, the registry still has the flag of the look before.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use kelva_base::clock::Clock;
use kelva_base::meter::{Flash, LifeUsed, PreEndOfLife, Reason, Wear};
use rustix::fs::{major, minor, stat};

/// Where Linux says what it knows of the devices.
const OF_LINUX: &str = "/sys";

/// The longest text that one of the files can have. The two estimates have ten bytes with the end of the line.
const LONGEST: u64 = 10;

/// The wear of the flash that holds the store, for the registry.
#[derive(Debug)]
pub(super) struct FlashWear {
    /// Where the system says what it knows of the devices. `None` when it is not Linux.
    system: Option<PathBuf>,
    store: Arc<Path>,
    clock: Clock,
    /// The folder of the device, once it was found.
    device: OnceLock<PathBuf>,
    is_flagged: AtomicBool,
}

impl FlashWear {
    /// That of the device with the file `store`. The boot clock is that of `clock`.
    pub(super) fn under(store: Arc<Path>, clock: Clock) -> Self {
        let system = cfg!(target_os = "linux").then(|| OF_LINUX.into());
        Self::as_said_in(system, store, clock)
    }

    const fn as_said_in(system: Option<PathBuf>, store: Arc<Path>, clock: Clock) -> Self {
        Self {
            system,
            store,
            clock,
            device: OnceLock::new(),
            is_flagged: AtomicBool::new(false),
        }
    }

    /// Reads it. That waits for the disk of the store until the device is found, and for none after that. A first answer that
    /// comes too late for the registry comes with the next reading.
    pub(super) fn look(&self) -> Flash {
        let (device, wear) = match self.folder() {
            Ok(folder) => {
                let name = folder.file_name().unwrap_or_default();
                let name = name.to_string_lossy().into_owned();
                let wear = self.wear(&name, &folder.join("device"));
                (Some(name), wear)
            }
            Err(reason) => (None, Err(reason)),
        };
        if wear.is_ok_and(|wear| wear.is_near_its_end()) {
            self.is_flagged.store(true, Ordering::Relaxed);
        }
        Flash {
            device,
            wear,
            is_flagged: self.is_flagged.load(Ordering::Relaxed),
        }
    }

    fn folder(&self) -> Result<&Path, Reason> {
        if let Some(folder) = self.device.get() {
            return Ok(folder);
        }
        let system = self.system.as_ref().ok_or(Reason::NotOnThisSystem)?;
        let number = stat(&*self.store).map_err(|_| Reason::NotRead)?.st_dev;
        let folder = folder_of(system, (major(number), minor(number)));
        let folder = folder.map_err(|_| Reason::NotRead)?;
        let folder = folder.ok_or(Reason::NotSupported)?;
        Ok(self.device.get_or_init(|| folder))
    }

    /// What the device `name` says in the folder `card`.
    fn wear(&self, name: &str, card: &Path) -> Result<Wear, Reason> {
        if name.starts_with("nvme") {
            return Err(Reason::NeedsPrivilege);
        }
        if !name.starts_with("mmcblk") {
            return Err(Reason::NotSupported);
        }
        let kind = text(&card.join("type")).map_err(|_| Reason::NotRead)?;
        // An SD card has such a name too.
        if kind != "MMC" {
            return Err(Reason::NotSupported);
        }
        let [life_a, life_b] = bytes(&card.join("life_time")).map(life);
        let [pre_end_of_life] = bytes(&card.join("pre_eol_info")).map(pre_end_of_life);
        Ok(Wear {
            since_boot: self.clock.now().monotonic().since_origin(),
            life_a,
            life_b,
            pre_end_of_life,
        })
    }
}

/// The folder in `system` of the whole device with the number `(major, minor)`, or that has a partition with it. `None` when
/// no device has it.
fn folder_of(system: &Path, (major, minor): (u32, u32)) -> io::Result<Option<PathBuf>> {
    let link = system.join(format!("dev/block/{major}:{minor}"));
    let folder = match fs::canonicalize(link) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        folder => folder?,
    };
    // Only a partition has this file.
    let is_partition = folder.join("partition").try_exists()?;
    let device = folder.parent().filter(|_| is_partition);
    Ok(Some(device.unwrap_or(&folder).to_owned()))
}

fn life(estimate: Option<u8>) -> Result<LifeUsed, Reason> {
    match estimate {
        Some(0) => Err(Reason::NotSupported),
        Some(tenths @ 1..=10) => Ok(LifeUsed::UpTo(tenths * 10)),
        Some(11) => Ok(LifeUsed::All),
        // Nobody has defined it.
        Some(_) | None => Err(Reason::NotRead),
    }
}

fn pre_end_of_life(information: Option<u8>) -> Result<PreEndOfLife, Reason> {
    match information {
        Some(0) => Err(Reason::NotSupported),
        Some(1) => Ok(PreEndOfLife::Normal),
        Some(2) => Ok(PreEndOfLife::Warning),
        Some(3) => Ok(PreEndOfLife::Urgent),
        Some(_) | None => Err(Reason::NotRead),
    }
}

/// The bytes in a file that has `N` of them, such as `0x01 0x0b`. Without exactly as many nobody knows which is which.
fn bytes<const N: usize>(file: &Path) -> [Option<u8>; N] {
    let text = text(file).unwrap_or_default();
    let bytes: Option<Vec<u8>> = text.split(' ').map(byte).collect();
    let bytes = bytes.and_then(|bytes| <[u8; N]>::try_from(bytes).ok());
    bytes.map_or([None; N], |bytes| bytes.map(Some))
}

fn byte(text: &str) -> Option<u8> {
    let digits = text.strip_prefix("0x")?;
    // `from_str_radix` takes a sign too.
    let is_byte = digits.len() == 2 && digits.bytes().all(|digit| digit.is_ascii_hexdigit());
    u8::from_str_radix(digits, 16).ok().filter(|_| is_byte)
}

/// What a small file says, without the end of its line. Of a longer one it has the beginning, with one byte more than any that
/// the node knows.
fn text(file: &Path) -> io::Result<String> {
    let mut text = String::new();
    let most = LONGEST + 1;
    File::open(file)?.take(most).read_to_string(&mut text)?;
    if text.ends_with('\n') {
        text.pop();
    }
    Ok(text)
}

#[cfg(test)]
mod tests;
