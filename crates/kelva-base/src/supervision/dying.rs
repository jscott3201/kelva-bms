//! How a test lets a thread of the node die in the worst way: of something that panics again when it is dropped.
//!
//! Whoever drops that on a thread of the standard library ends the process. A [`Thread`](super::Thread) has let go of it
//! before it ends.

use std::cell::RefCell;
use std::panic::panic_any;
use std::sync::mpsc::Sender;

/// What the panic carries.
struct DiesAgain;

#[expect(
    clippy::panic,
    reason = "the panic is the fault that the test asked for"
)]
impl Drop for DiesAgain {
    fn drop(&mut self) {
        panic!("a test wanted this panic, in what the first one carried");
    }
}

/// Tells that the thread is gone.
struct Last(Sender<()>);

impl Drop for Last {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

thread_local! {
    /// The standard library drops this when it is done with everything else of the thread, also with what it died of.
    static LAST: RefCell<Option<Last>> = const { RefCell::new(None) };
}

/// Lets the calling thread die of something that panics again when it is dropped. `is_gone` hears of the real end of the
/// thread, whether or not somebody has caught the panic by then. It hears nothing when the process ends of it.
///
/// # Panics
///
/// Always.
#[expect(
    clippy::panic,
    reason = "the panic is the fault that the test asked for"
)]
pub fn die_again(is_gone: Sender<()>) -> ! {
    LAST.set(Some(Last(is_gone)));
    panic_any(DiesAgain)
}
