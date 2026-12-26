//! A fault for a program that a test runs as a process of its own. The test has no [`Pulse`](crate::supervision::Pulse)
//! there, so it says in the environment which part is to fail, and makes a file when it is time.

use std::fs;
use std::path::PathBuf;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use tokio::runtime::Handle;

/// The variable that says it, as `<numbers> <panic, block, hold or freeze> <file>`. A number is that of a
/// [heartbeat](crate::supervision::Heartbeat), in the order in which the program makes them, from 1 on. There can be several,
/// with a comma between two: a part that is started again has another heartbeat. The first mark of one of them after
/// the file is there takes the fault and removes the file, so the test sees that. A part that blocks does so for good. One
/// that is held goes on when the file is there again, and removes it again. Then the next file holds it once more. One that
/// freezes is a task, and blocks every worker of its runtime for good. That happens once in a program, and the file goes only
/// when all of them are blocked.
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

#[derive(Debug, PartialEq, Eq)]
struct Wanted {
    numbers: Vec<u64>,
    does: Does,
    file: PathBuf,
}

impl Wanted {
    #[expect(
        clippy::panic,
        reason = "a test that says it wrong has to fail, and no build that a site runs has this"
    )]
    fn read(text: &str) -> Self {
        let words: Vec<_> = text.splitn(3, ' ').collect();
        if let [numbers, does, file] = *words
            && let Ok(numbers) = numbers.split(',').map(str::parse).collect()
            && let Some(does) = match does {
                "panic" => Some(Does::Panic),
                "block" => Some(Does::Block),
                "hold" => Some(Does::Hold),
                "freeze" => Some(Does::Freeze),
                _ => None,
            }
        {
            let file = file.into();
            return Self {
                numbers,
                does,
                file,
            };
        }
        panic!(
            "{FROM_OUTSIDE} is {text:?}, and wants numbers, panic, block, hold or freeze, and a file"
        );
    }

    /// Whether it is time. It is so once for each file.
    fn is_due(&self) -> bool {
        if self.does == Does::Freeze {
            return self.file.exists() && !FREEZES.swap(true, Ordering::Relaxed);
        }
        fs::remove_file(&self.file).is_ok()
    }
}

/// What the environment wants of one heartbeat.
#[derive(Debug)]
pub(super) struct FromOutside(Option<&'static Wanted>);

impl Default for FromOutside {
    fn default() -> Self {
        let number = 1 + MADE.fetch_add(1, Ordering::Relaxed);
        Self(
            WANTED
                .as_ref()
                .filter(|wanted| wanted.numbers.contains(&number)),
        )
    }
}

impl FromOutside {
    /// Takes the fault when it is time, as a mark does. Gives whether the part is to panic.
    pub(super) fn strike(&self) -> bool {
        let Some(wanted) = self.0.filter(|wanted| wanted.is_due()) else {
            return false;
        };
        match wanted.does {
            Does::Panic => return true,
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
                let _ = fs::remove_file(&wanted.file);
                block()
            }
            Does::Hold => {
                while !wanted.is_due() {
                    thread::sleep(Duration::from_millis(5));
                }
            }
        }
        false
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
    fn it_is_one_or_more_numbers_a_fault_and_a_file() {
        for (word, does) in [
            ("panic", Does::Panic),
            ("block", Does::Block),
            ("hold", Does::Hold),
            ("freeze", Does::Freeze),
        ] {
            let expected = Wanted {
                numbers: vec![1, 12],
                does,
                file: "/a folder/file".into(),
            };
            let wanted = Wanted::read(&format!("1,12 {word} /a folder/file"));
            assert_eq!(wanted, expected);
        }
        for wrong in ["", "1", "1 block", "one block f", "1 stall f", "1, panic f"] {
            assert!(
                std::panic::catch_unwind(|| Wanted::read(wrong)).is_err(),
                "{wrong}"
            );
        }
    }
}
