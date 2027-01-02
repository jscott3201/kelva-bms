//! What is told of the health of the networks and the devices: an entry in the journal when a trouble begins, and one when it
//! is over, however often it comes and goes in between.
//!
//! [`Telling`] is a plain function of the health, the time and the store: whoever runs it gives it a [look](Telling::look) once a
//! second. It has no thread, waits for nothing but the store and reads no clock but that of the stamps. Nothing runs it yet.
//!
//! **What is told is the worst state of the last ten minutes,** and a state that is worse at the first looks is held back for a
//! minute. That is the [rule](kelva_base::told_state). Here is which [states](words) a network and a device have, and how what is
//! told gets into the store.
//!
//! # The row
//!
//! Each network and device that was told to be in trouble has a [row](rows::SHAPE). It is written in one change with the
//! [entry](entries) that told of it, and the change holds only when the row is as it was left. So both are there or neither,
//! and a start goes on from the rows: a device that was lost before and still is has no second entry. **Until the rows were read
//! nothing is told.**
//!
//! While the store takes no change the rule goes on, and the last state that it told is written when the store takes changes
//! again. That one entry goes from the state of the row to that one, with the sum of the changes and one time. When the last
//! state is that of the row again, there is no entry, and the sum goes into the next one. What a start finds is only the row, so
//! a trouble that began and was over while the store was closed is gone with the process.
//!
//! # A try without an answer
//!
//! When nobody knows whether a change is stored, the next look reads the rows before it tries anything of that network or device:
//!
//! | The row | What it means |
//! | --- | --- |
//! | As it was before the try | The try was not stored. What is told by now is tried |
//! | As the try wanted it, with another number, or gone as it wanted | It was stored. Its changes are not counted again, and what is told by now is held against this row |
//! | Anything else | Somebody has changed it by hand. The log says so, and everything begins anew from the rows, as after a start |
//!
//! # A row that cannot be read
//!
//! It is taken away, in a change of its own, before anything is told of its network or device, and the log says what stood
//! there. That device then begins as a new one: still lost, it has one more entry. When the whole table cannot be read, nothing
//! is taken away and nothing is told of anything. Each look tries it once again, and the log says it once until it can be read.
//!
//! The design is the troubleshooting toolbox note, `docs/design/troubleshooting-toolbox.md`, "Health events on the
//! timeline" (AIO-1316).

pub(super) mod entries;
mod rows;
mod trouble;
mod words;

use std::collections::{BTreeMap, BTreeSet};
use std::mem;
use std::time::Duration;

use kelva_base::clock::Moment;
use kelva_base::id::ServiceId;
use kelva_base::journal::{NotAppended, Stamps};
use kelva_base::store::ChangeError;
use kelva_base::told_state::Damping;
use kelva_drivers::contract::NetworkHealth;
use tracing::{error, warn};

use self::rows::{Keeps, Row, Rows};
use self::trouble::{Seen, Tells, Tried, Trouble};
use self::words::{DeviceTold, NetworkTold, State, counts_as};

/// The two times of the rule. They are no settings, because the rule was tried with these.
const DAMPING: Damping = Damping {
    hold_back: Duration::from_secs(60),
    better_for: Duration::from_secs(600),
};

/// One network of the site with its devices, at one look.
pub(super) struct SeenNetwork<'a> {
    /// What the driver says of it. Every device of the network is in it.
    health: &'a NetworkHealth,
    /// How the network itself counts, and `None` when that is not known. The devices count by what the driver says.
    counts_as: Option<NetworkTold>,
    /// How often that has changed, as a number that runs on.
    changes: u64,
}

/// Tells of the networks and devices of a site.
pub(super) struct Telling {
    /// The one who writes the entries.
    by: ServiceId,
    stamps: Stamps,
    /// Whether the node starts, so that no change since then was told. A service that starts again alone finds a driver that
    /// has counted for a while.
    starts_with_the_node: bool,
    /// `None` until the rows were read.
    kept: Option<Kept>,
    /// Rows that were there at the last reading, and that the store has not taken away yet.
    unreadable: Vec<rows::Unreadable>,
    /// Whether the log says that the table cannot be read.
    has_said_it: bool,
    /// Who is first at the next look. It is the one after the last that the store refused, so one that it never takes holds up
    /// no other.
    first: usize,
}

/// Everything that something is told of.
struct Kept {
    networks: Troubles<NetworkTold>,
    devices: Troubles<DeviceTold>,
}

type Troubles<S> = BTreeMap<<S as State>::Of, Trouble<S>>;

impl Telling {
    /// For a start of the node, or `starts_with_the_node` is false and the service starts again alone.
    pub(super) const fn new(by: ServiceId, stamps: Stamps, starts_with_the_node: bool) -> Self {
        Self {
            by,
            stamps,
            starts_with_the_node,
            kept: None,
            unreadable: Vec::new(),
            has_said_it: false,
            first: 0,
        }
    }

    /// Takes a look at the whole `site` at `at`, and stores what is to be told. A network or device that is not in `site` is
    /// no longer in it, and its trouble is over.
    ///
    /// It asks for the rows once at most, and when it does not get them it makes no change. It makes none after the first that
    /// the store does not take, either, because each may wait as long as the store lets it. The removal of a row that cannot be
    /// read is apart from that: one that the store never takes holds up nobody else.
    ///
    /// # Errors
    ///
    /// Why the store did not take the last change that was tried. Nothing is lost by that: a later look tries again.
    pub(super) fn look(
        &mut self,
        store: &mut dyn Keeps,
        at: Moment,
        site: &[SeenNetwork<'_>],
    ) -> Result<(), ChangeError<NotAppended>> {
        let asks = self.asks_for_the_rows();
        let rows = asks.then(|| self.rows(store)).flatten();
        let is_closed = asks && rows.is_none();
        if let Some(rows) = &rows {
            self.settle(rows);
        }
        let (networks, devices) = (networks_of(site), devices_of(site));
        let stamps = &self.stamps;
        let kept = match (&mut self.kept, rows) {
            (Some(kept), _) => kept,
            (None, None) => return Ok(()),
            (kept @ None, Some(rows)) => {
                let is_new = mem::take(&mut self.starts_with_the_node);
                kept.insert(Kept {
                    networks: from_the_rows(rows.networks, &networks, is_new),
                    devices: from_the_rows(rows.devices, &devices, is_new),
                })
            }
        };
        look_at(&mut kept.networks, at, &networks, stamps);
        look_at(&mut kept.devices, at, &devices, stamps);
        if is_closed {
            return Ok(());
        }
        let taken_away = self.take_away(store);
        let told = self.tell(store, at);
        taken_away.and(told)
    }

    /// Whether something turns on the rows: at the beginning, after a try without an answer, and while one cannot be read.
    fn asks_for_the_rows(&self) -> bool {
        let waits = |kept: &Kept| {
            let (mut networks, mut devices) = (kept.networks.values(), kept.devices.values());
            networks.any(Trouble::is_lost) || devices.any(Trouble::is_lost)
        };
        !self.unreadable.is_empty() || self.kept.as_ref().is_none_or(waits)
    }

    /// Reads the rows. What is wrong with them, or with the table, is in the log once.
    fn rows(&mut self, store: &mut dyn Keeps) -> Option<Rows> {
        match store.rows() {
            Ok(rows) => {
                self.has_said_it = false;
                for row in &rows.unreadable {
                    if !self.unreadable.contains(row) {
                        let (subject, state) = (&row.subject, &row.state);
                        warn!(
                            subject,
                            state,
                            "a row of what is told of the networks and devices cannot be read and is taken away"
                        );
                    }
                }
                self.unreadable.clone_from(&rows.unreadable);
                Some(rows)
            }
            Err(error) => {
                if !mem::replace(&mut self.has_said_it, true) {
                    error!(%error, "what was told of the networks and devices cannot be read");
                }
                None
            }
        }
    }

    /// Finds out what became of the tries that had no answer. When a row was changed by hand, everything begins anew from these
    /// rows.
    fn settle(&mut self, rows: &Rows) {
        let Some(kept) = &mut self.kept else { return };
        let by_hand = settled(&mut kept.networks, &rows.networks, &rows.unreadable)
            .or_else(|| settled(&mut kept.devices, &rows.devices, &rows.unreadable));
        if let Some(subject) = by_hand {
            self.begin_anew(&subject);
        }
    }

    fn begin_anew(&mut self, subject: &dyn std::fmt::Display) {
        warn!(
            %subject,
            "somebody has changed the row of what is told, so this goes on from the rows as they are now"
        );
        self.kept = None;
    }

    /// Takes the rows away that cannot be read. Only right after they were read: one of them may be gone already, and another row
    /// may have its row id since.
    fn take_away(&mut self, store: &mut dyn Keeps) -> Result<(), ChangeError<NotAppended>> {
        while let Some(row) = self.unreadable.last() {
            let change = row
                .goes()
                .map_err(|error| ChangeError::NotStored(error.into()))?;
            store.change(&change)?;
            self.unreadable.pop();
        }
        Ok(())
    }

    /// Stores what is told and is not in the store, one after the other.
    fn tell(&mut self, store: &mut dyn Keeps, at: Moment) -> Result<(), ChangeError<NotAppended>> {
        let Some(kept) = &mut self.kept else {
            return Ok(());
        };
        let networks = kept.networks.values_mut().map(|it| it as &mut dyn Tells);
        let devices = kept.devices.values_mut().map(|it| it as &mut dyn Tells);
        let mut all: Vec<_> = networks.chain(devices).collect();
        let first = self.first.checked_rem(all.len()).unwrap_or_default();
        all.rotate_left(first);
        for (place, it) in all.into_iter().enumerate() {
            // As long as a row of it may still be there, another one would not go in.
            if self.unreadable.iter().any(|row| row.is_of(it.of())) {
                continue;
            }
            match it.tell(store, self.by, at) {
                Ok(Tried::InOrder) => {}
                Ok(Tried::ChangedByHand) => {
                    let subject = it.of();
                    self.begin_anew(&subject);
                    return Ok(());
                }
                Err(error) => {
                    self.first = first + place + 1;
                    return Err(error);
                }
            }
        }
        Ok(())
    }
}

/// The networks at a look.
fn networks_of<'a>(site: &[SeenNetwork<'a>]) -> Vec<Seen<'a, NetworkTold>> {
    let network = |it: &SeenNetwork<'a>| Seen {
        of: it.health.network,
        state: it.counts_as,
        changes: it.changes,
        network: None,
        health: it.health,
    };
    site.iter().map(network).collect()
}

/// The devices of all networks at a look.
fn devices_of<'a>(site: &[SeenNetwork<'a>]) -> Vec<Seen<'a, DeviceTold>> {
    let devices = site.iter().flat_map(|SeenNetwork { health, .. }| {
        let on_it = health.devices.iter().map(move |device| (health, device));
        on_it.map(|(network, device)| Seen {
            of: device.device,
            state: counts_as(network.state, device.state),
            changes: device.changes,
            network: Some(network.network),
            health: device,
        })
    });
    devices.collect()
}

/// Everything that has a row or is `seen`. What the driver has counted until now was told, unless it `is_new`.
fn from_the_rows<S: State>(
    mut rows: BTreeMap<S::Of, Row<S>>,
    seen: &[Seen<'_, S>],
    is_new: bool,
) -> Troubles<S> {
    let begin = |of, row, count| (of, Trouble::new(of, row, count));
    let count = |changes| if is_new { 0 } else { changes };
    let seen = seen.iter();
    let seen: Troubles<S> = seen
        .map(|it| begin(it.of, rows.remove(&it.of), count(it.changes)))
        .collect();
    let no_longer = rows.into_iter().map(|(of, row)| begin(of, Some(row), 0));
    seen.into_iter().chain(no_longer).collect()
}

/// Gives the rule of each its look, and ends each that is no longer `seen`. That one is forgotten when nothing of it is left to
/// store.
fn look_at<S: State>(kept: &mut Troubles<S>, at: Moment, seen: &[Seen<'_, S>], stamps: &Stamps) {
    let here: BTreeSet<_> = seen.iter().map(|it| it.of).collect();
    for it in seen {
        let trouble = kept.entry(it.of);
        let trouble = trouble.or_insert_with(|| Trouble::new(it.of, None, 0));
        trouble.sees(at, it, stamps);
    }
    kept.retain(|of, trouble| {
        here.contains(of) || {
            trouble.is_gone(at, stamps);
            trouble.is_open()
        }
    });
}

/// Finds out what became of the tries of these. Gives one whose row was changed by hand, if there is any.
fn settled<S: State>(
    kept: &mut Troubles<S>,
    rows: &BTreeMap<S::Of, Row<S>>,
    unreadable: &[rows::Unreadable],
) -> Option<String> {
    kept.iter_mut().find_map(|(of, trouble)| {
        let is_garbled = trouble.is_lost() && unreadable.iter().any(|row| row.is_of(*of));
        (is_garbled || !trouble.settles(rows.get(of).copied())).then(|| of.to_string())
    })
}

#[cfg(test)]
mod tests;
