//! A fault for a program that a test runs as a process of its own. The test has no [`Pulse`](crate::supervision::Pulse)
//! there, so it says in the environment which part is to fail, and makes a file when it is time.

use std::fs;
use std::path::PathBuf;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

use super::Fault;

/// The variable that says it, as `<number> <panic or block> <file>`. The number is that of a
/// [heartbeat](crate::supervision::Heartbeat), in the order in which the program makes them, from 1 on. Its first mark after
/// the file is there takes the fault and removes the file, so the test sees that. A part that blocks does so for good.
///
/// It is read once, when the program makes its first heartbeat. A program with something else in it panics there.
pub const FROM_OUTSIDE: &str = "KELVA_TEST_FAULT";

/// The fault that the environment wants, if it does.
static WANTED: LazyLock<Option<Wanted>> = LazyLock::new(|| {
    let text = std::env::var_os(FROM_OUTSIDE)?;
    Some(Wanted::read(&text.to_string_lossy()))
});

/// How many heartbeats the program has made.
static MADE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, PartialEq, Eq)]
struct Wanted {
    number: u64,
    fault: Fault,
    file: PathBuf,
}

impl Wanted {
    #[expect(
        clippy::panic,
        reason = "a test that says it wrong has to fail, and no build that a site runs has this"
    )]
    fn read(text: &str) -> Self {
        let words: Vec<_> = text.splitn(3, ' ').collect();
        if let [number, fault, file] = *words
            && let Ok(number) = number.parse()
            && let Some(fault) = match fault {
                "panic" => Some(Fault::Panic),
                "block" => Some(Fault::Block),
                _ => None,
            }
        {
            let file = file.into();
            return Self {
                number,
                fault,
                file,
            };
        }
        panic!("{FROM_OUTSIDE} is {text:?}, and wants a number, panic or block, and a file");
    }

    /// Whether it is time. It is so once.
    fn is_due(&self) -> bool {
        fs::remove_file(&self.file).is_ok()
    }
}

/// What the environment wants of one heartbeat.
#[derive(Debug)]
pub(super) struct FromOutside(Option<&'static Wanted>);

impl Default for FromOutside {
    fn default() -> Self {
        let number = 1 + MADE.fetch_add(1, Ordering::Relaxed);
        Self(WANTED.as_ref().filter(|wanted| wanted.number == number))
    }
}

impl FromOutside {
    /// Takes the fault when it is time, as a mark does. Gives whether the part is to panic.
    pub(super) fn strike(&self) -> bool {
        let Some(wanted) = self.0.filter(|wanted| wanted.is_due()) else {
            return false;
        };
        if wanted.fault == Fault::Panic {
            return true;
        }
        loop {
            thread::park();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_a_number_a_fault_and_a_file() {
        let wanted = Wanted::read("12 block /a folder/file");
        let file = "/a folder/file".into();
        let fault = Fault::Block;
        let number = 12;
        assert_eq!(
            wanted,
            Wanted {
                number,
                fault,
                file
            }
        );
        for wrong in ["", "1", "1 block", "one block f", "1 stall f", "-1 panic f"] {
            assert!(
                std::panic::catch_unwind(|| Wanted::read(wrong)).is_err(),
                "{wrong}"
            );
        }
    }
}
