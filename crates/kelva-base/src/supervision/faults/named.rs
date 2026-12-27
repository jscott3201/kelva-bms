//! The faults for a part that a test names, whether it calls the [kit](super) or says it in the environment. The process has
//! one list of them.

use std::sync::atomic::Ordering;
use std::sync::{Arc, LazyLock, Mutex};

use super::from_outside::{self, Wanted};
use super::{Fault, Held, lock};

/// A fault, by the way in which the test tells of it.
#[derive(Debug)]
pub(super) enum Way {
    /// A call put it in, and the test holds the other end.
    Held(Held),
    /// The environment wants it, and a file says when.
    FromOutside(Arc<Wanted>),
}

/// A fault for the part with this code.
struct Named {
    part: String,
    way: Way,
}

/// In the order in which they were put in. Those of the environment are the first, and stay.
static LIST: LazyLock<Mutex<Vec<Named>>> = LazyLock::new(|| {
    let wanted = from_outside::of_the_environment();
    let named = wanted.into_iter().map(|(part, wanted)| Named {
        part,
        way: Way::FromOutside(Arc::new(wanted)),
    });
    Mutex::new(named.collect())
});

/// Reads what the environment wants, unless that was done before. It panics when that is wrong.
pub(super) fn reads_the_environment() {
    LazyLock::force(&LIST);
}

/// Adds one for this part, behind those that it has.
pub(super) fn add(part: &str, way: Way) {
    let part = part.to_owned();
    lock(&LIST).push(Named { part, way });
}

/// The next one for a mark of `part`, if there is one that it `can_have`.
pub(super) fn take(part: &str, can_have: impl Fn(Fault) -> bool) -> Option<Way> {
    let mut list = lock(&LIST);
    // Somebody can have let go before the part came to it.
    list.retain(|it| !matches!(&it.way, Way::Held(held) if !held.is_wanted()));
    let at = list.iter().position(|it| {
        it.part == part
            && match &it.way {
                Way::Held(held) => can_have(held.fault),
                // A stall alone has another place, and the environment has none.
                Way::FromOutside(wanted) => can_have(Fault::Block) && wanted.is_due(),
            }
    })?;
    if let Way::FromOutside(wanted) = &list[at].way {
        return Some(Way::FromOutside(Arc::clone(wanted)));
    }
    let taken = list.remove(at).way;
    if let Way::Held(held) = &taken {
        held.is_taken.store(true, Ordering::Release);
    }
    Some(taken)
}
