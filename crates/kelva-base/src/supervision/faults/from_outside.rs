//! Faults for a program that a test runs as a process of its own. The test can call nothing there, so it says in the
//! environment which part is to fail, and makes a file when it is time.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use tokio::runtime::Handle;

/// The variable that says it, as `<part> <panic, block, hold or freeze> <file>`. There can be several, each on a line of its
/// own and with a file of its own. The part is named by its [code](crate::supervision::Heartbeat::of).
///
/// The first mark of the part after the file is there takes the fault and removes the file, so the test sees that. When the
/// file is there again, so is the fault, for the same heartbeat or for that of the part's next start. A part that blocks does so
/// for good. One that is held goes on when the file is there again, and removes it again. Then the next file holds it once more.
/// One that freezes is a task, and blocks every worker of its runtime for good. That happens once in a program, and the file
/// goes only when all of them are blocked.
///
/// It is read once, when the program makes its first heartbeat for a part. A program with something else in it panics there.
pub const FROM_OUTSIDE: &str = "KELVA_TEST_FAULT";

/// Whether a runtime was frozen, or is about to be.
static FREEZES: AtomicBool = AtomicBool::new(false);

/// What the part does at its fault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Does {
    Panic,
    Block,
    Hold,
    Freeze,
}

/// A fault that the environment wants.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Wanted {
    does: Does,
    file: PathBuf,
}

/// What the environment wants, each with the part that it is for.
pub(super) fn of_the_environment() -> Vec<(String, Wanted)> {
    let text = std::env::var_os(FROM_OUTSIDE).unwrap_or_default();
    text.to_string_lossy().lines().map(Wanted::read).collect()
}

impl Wanted {
    /// Reads one line.
    #[expect(
        clippy::panic,
        reason = "a test that says it wrong has to fail, and no build that a site runs has this"
    )]
    pub(super) fn read(line: &str) -> (String, Self) {
        let words: Vec<_> = line.splitn(3, ' ').collect();
        let is_a_code = |part: &str| {
            let mut letters = part.bytes();
            !part.is_empty() && letters.all(|it| it.is_ascii_lowercase() || it == b'_')
        };
        if let [part, does, file] = *words
            && is_a_code(part)
            && !file.is_empty()
            && let Some(does) = match does {
                "panic" => Some(Does::Panic),
                "block" => Some(Does::Block),
                "hold" => Some(Does::Hold),
                "freeze" => Some(Does::Freeze),
                _ => None,
            }
        {
            let file = file.into();
            return (part.to_owned(), Self { does, file });
        }
        panic!(
            "{FROM_OUTSIDE} has {line:?}, and wants a part, panic, block, hold or freeze, and a file"
        );
    }

    /// Whether it is time. It is so once for each file.
    pub(super) fn is_due(&self) -> bool {
        if self.does == Does::Freeze {
            return self.file.exists() && !FREEZES.swap(true, Ordering::Relaxed);
        }
        fs::remove_file(&self.file).is_ok()
    }

    /// Does it, as a mark does when it is time.
    #[expect(
        clippy::panic,
        reason = "the test wants the part to panic here, and no build that a site runs has this"
    )]
    pub(super) fn strike(&self) {
        match self.does {
            Does::Panic => panic!("the environment wanted this panic"),
            Does::Block => block(),
            Does::Freeze => {
                let runtime = Handle::current();
                let others = runtime.metrics().num_workers() - 1;
                let (tell, told) = channel();
                // From outside: what a worker spawns last waits for that worker alone.
                thread::spawn(move || {
                    for _ in 0..others {
                        let tell = tell.clone();
                        runtime.spawn(async move {
                            let _ = tell.send(());
                            block()
                        });
                    }
                });
                // Each keeps a worker for good, so all of them have one when the last has told.
                told.iter().take(others).for_each(drop);
                let _ = fs::remove_file(&self.file);
                block()
            }
            Does::Hold => {
                while !self.is_due() {
                    thread::sleep(Duration::from_millis(5));
                }
            }
        }
    }
}

fn block() -> ! {
    loop {
        thread::park();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_a_part_a_fault_and_a_file() {
        for (word, does) in [
            ("panic", Does::Panic),
            ("block", Does::Block),
            ("hold", Does::Hold),
            ("freeze", Does::Freeze),
        ] {
            let expected = Wanted {
                does,
                file: "/a folder/file".into(),
            };
            let wanted = Wanted::read(&format!("scan_thread {word} /a folder/file"));
            assert_eq!(wanted, ("scan_thread".to_owned(), expected));
        }
        for wrong in [
            "",
            "api",
            "api block",
            "api block ",
            "api stall f",
            "3 block f",
            "API block f",
            " block f",
            "api  block f",
        ] {
            assert!(
                std::panic::catch_unwind(|| Wanted::read(wrong)).is_err(),
                "{wrong}"
            );
        }
    }
}
