//! How a test lets a thread of the node die in the worst way: of something that panics again when it is dropped.
//!
//! When nobody has the handle of a thread of the standard library any more, that ends the process. Whoever joins such a
//! thread gets the second panic instead. A [`Thread`](super::Thread) has let go of what it died of before it ends.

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
    /// The standard library drops this after the whole stack of the thread, and after what it died of if that is dropped on
    /// the thread at all. Other values of this kind can go later.
    static LAST: RefCell<Option<Last>> = const { RefCell::new(None) };
}

/// Lets the calling thread die of something that panics again when it is dropped. `is_gone` hears of it
/// once the stack of the thread is gone, whether or not somebody has caught the panic by then. It hears nothing when the
/// process ends of it.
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
