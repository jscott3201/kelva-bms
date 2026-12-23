//! Reads the clock chip that Linux took its time from at the boot.
//!
//! Each chip has a folder in `/sys/class/rtc`. The file `hctosys` in it is 1 for the one that Linux set the system clock
//! from, and `since_epoch` has the chip's own time in whole seconds. That a chip was read at the boot does not say that it
//! had the right time, so the time counts too, and always that of the same chip.

use std::fs::{File, read_dir};
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::Clock;
use kelva_base::supervision::Thread;

use super::judge::Chip;

/// Where Linux has its clock chips.
pub(super) const OF_LINUX: &str = "/sys/class/rtc";

/// The longest text that a file can have. The largest number of seconds has 20 digits, and a line end comes after it.
const LONGEST: usize = 21;

/// The most chips that are looked at. A box has one or two.
const MOST: usize = 32;

/// Reads the chip on a thread of its own, because a chip on a bus that is stuck keeps whoever reads it waiting.
pub(super) struct Reader {
    folder: PathBuf,
    clock: Clock,
    /// The read that has not answered yet. There is one at most.
    asked: Option<Receiver<Chip>>,
}

impl Reader {
    pub(super) const fn new(folder: PathBuf, clock: Clock) -> Self {
        Self {
            folder,
            clock,
            asked: None,
        }
    }

    /// Asks the chip, unless it was asked before and has not answered. Waits no longer than `limit` for the answer. One that
    /// comes later is for the next call, and has the time that the system clock had with it.
    pub(super) fn read(&mut self, limit: Duration) -> Chip {
        let asked = match self.asked.take() {
            Some(asked) => asked,
            None => match self.ask() {
                Ok(asked) => asked,
                Err(_) => return Chip::Unreadable,
            },
        };
        match asked.recv_timeout(limit) {
            Ok(chip) => chip,
            Err(RecvTimeoutError::Timeout) => {
                self.asked = Some(asked);
                Chip::Unreadable
            }
            Err(RecvTimeoutError::Disconnected) => Chip::Unreadable,
        }
    }

    fn ask(&self) -> io::Result<Receiver<Chip>> {
        let (tell, told) = channel();
        let (folder, clock) = (self.folder.clone(), self.clock.clone());
        Thread::spawn("kelva-chip", move || {
            // Nobody waits for it once the node stops.
            let _ = tell.send(read(&folder, &clock));
        })?;
        Ok(told)
    }
}

/// What the chips in `folder` say. The time of the system clock is read right after that of the chip.
fn read(folder: &Path, clock: &Clock) -> Chip {
    match find(folder) {
        Ok(None) => Chip::None,
        Ok(Some(seconds)) => {
            let system = clock.now().civil();
            let chip = UNIX_EPOCH.checked_add(Duration::from_secs(seconds));
            chip.map_or(Chip::Unreadable, |chip| Chip::Tells { chip, system })
        }
        Err(_) => Chip::Unreadable,
    }
}

/// The time of the chip that the system clock was set from. `None` when it was set from none.
fn find(folder: &Path) -> io::Result<Option<u64>> {
    let chips = match read_dir(folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        chips => chips?,
    };
    let mut answer = Ok(None);
    for chip in chips.take(MOST) {
        let chip = chip?.path();
        match number(&chip.join("hctosys")) {
            Ok(1) => return number(&chip.join("since_epoch")).map(Some),
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            // It can be the one. Another one can still say that it is.
            Err(error) => answer = Err(error),
        }
    }
    answer
}

/// The number in a file that has digits and a line end, and nothing else.
fn number(file: &Path) -> io::Result<u64> {
    let mut text = String::new();
    // One byte more shows that there is more.
    File::open(file)?
        .take(LONGEST as u64 + 1)
        .read_to_string(&mut text)?;
    let digits = text.strip_suffix('\n').unwrap_or(&text);
    // `parse` takes a sign too.
    let is_number = digits.bytes().all(|byte| byte.is_ascii_digit()) && text.len() <= LONGEST;
    let number = digits.parse().ok().filter(|_| is_number);
    number.ok_or_else(|| ErrorKind::InvalidData.into())
}

#[cfg(test)]
mod tests;
