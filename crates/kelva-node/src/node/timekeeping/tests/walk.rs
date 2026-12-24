//! A node that is killed, stopped and started again at random, held against a judge that sees the same. That one forgets
//! only when the journal has nothing of the trust: then a node may look at the clock chip again.

use super::*;

/// How many walks there are, and how many looks each of them has.
const WALKS: u64 = 100;
const LOOKS: u32 = 14;

/// The same numbers each time (`SplitMix64`).
struct Random(u64);

impl Random {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut it = self.0;
        it = (it ^ (it >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        it = (it ^ (it >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (it ^ (it >> 31)) % limit
    }

    fn one_of<T: Copy>(&mut self, all: &[T]) -> T {
        all[usize::try_from(self.below(all.len() as u64)).unwrap()]
    }
}

struct Walk {
    site: Site,
    random: Random,
    has_chip: bool,
    is_synchronised: bool,
    /// By how much the clock is set by hand the next time. No sum of these is ever nothing.
    by: i64,
    judge: Judge,
    /// Whether the journal can miss what the judge knows, since a kill or a stop whose last entry was refused. It ends when
    /// both have seen a synchronisation.
    has_forgotten: bool,
    story: Vec<String>,
}

impl Walk {
    fn new(seed: u64) -> Self {
        let site = Site::new();
        let mut random = Random(seed << 32);
        Self {
            has_chip: random.below(2) == 0,
            is_synchronised: false,
            by: 5,
            judge: Self::who_knows_nothing(&site),
            has_forgotten: false,
            story: Vec::new(),
            site,
            random,
        }
    }

    fn who_knows_nothing(site: &Site) -> Judge {
        let facts = Facts {
            build_date: Some(UNIX_EPOCH),
            newest: judge::Newest::None,
        };
        Judge::new(facts, None, site.clock.clock().now().into())
    }

    /// The time that it is.
    fn right_time(&self) -> SystemTime {
        noon() + self.site.clock.clock().now().monotonic().since_origin()
    }

    /// Something becomes of the clock, or nothing.
    fn something_happens(&mut self) {
        let what = self.random.below(8);
        match what {
            0..=2 => {
                let by = self.random.one_of(&[self.by, -self.by]);
                self.by *= 2;
                self.is_synchronised = false;
                let (clock, system) = (self.site.clock.clone(), self.site.system.clone());
                let is_set = move || {
                    set_by(&clock, by);
                    system.says(false);
                };
                match what {
                    0 => self.site.system.after_an_answer(is_set),
                    _ => is_set(),
                }
                self.story.push(format!("set by {by}, way {what}"));
            }
            3 => {
                self.site.clock.set_civil(self.right_time());
                self.is_synchronised = true;
                self.site.system.says(true);
                self.story.push("synchronised".to_owned());
            }
            4 => {
                self.is_synchronised = false;
                self.site.system.says(false);
                self.story.push("the server is gone".to_owned());
            }
            _ => {}
        }
    }

    /// The judge sees what the node has just seen.
    fn look(&mut self) -> TrustReason {
        let now = self.site.clock.clock().now();
        let kernel = match self.is_synchronised {
            true => Kernel::Synchronised(SECOND / 10),
            false => Kernel::NotSynchronised,
        };
        let chip = match self.has_chip {
            true => Chip::Tells {
                chip: self.right_time(),
                system: now.civil(),
            },
            false => Chip::None,
        };
        let found = self.judge.look(Seen {
            now: now.into(),
            kernel,
            chip,
        });
        found.now.state.reason
    }

    fn start(&mut self) -> Process {
        if self.has_chip {
            let time = self.right_time().duration_since(UNIX_EPOCH).unwrap();
            self.site
                .system
                .chip("rtc0", "1\n", &format!("{}\n", time.as_secs()));
        }
        if self.story.is_empty() || self.site.bodies(CHANGED).is_empty() {
            // The chip may be looked at again.
            self.judge = Self::who_knows_nothing(&self.site);
        }
        let node = self.site.begin("first");
        self.look();
        node
    }

    /// The node ends, and starts again after a while in which more can happen.
    fn restart(&mut self, mut node: Process) -> Process {
        let is_killed = self.random.below(2) == 0;
        let is_refused = !is_killed && self.random.below(4) == 0;
        if !is_killed {
            if is_refused {
                self.site.move_store(true);
            }
            node.watch.look_at_the_end(&mut node.entries);
            self.look();
            while node.by_hand.store_next().is_some() {}
            if is_refused {
                self.site.move_store(false);
            }
        }
        self.has_forgotten |= is_killed || is_refused;
        self.story
            .push(format!("killed {is_killed}, refused {is_refused}"));
        drop(node);
        self.site
            .clock
            .advance(self.random.one_of(&[1, 70]) * SECOND);
        self.something_happens();
        self.start()
    }

    fn goes(mut self) {
        let mut node = self.start();
        for _ in 0..LOOKS {
            if self.random.below(4) == 0 {
                node = self.restart(node);
            } else {
                self.something_happens();
            }
            let time = self.random.one_of(&[1, 1, 5, 30, 61, 86_400, 8 * 86_400]);
            self.site.clock.advance(time * SECOND);
            node.watch.look(&mut node.entries);
            let expected = self.look();
            // The store takes some of what there is to store, or refuses all of it.
            let (is_refused, most) = (self.random.below(5) == 0, self.random.below(4));
            if is_refused {
                self.site.move_store(true);
            }
            for _ in 0..most {
                node.by_hand.store_next();
            }
            if is_refused {
                self.site.move_store(false);
            }
            let found = node.reason();
            self.story.push(format!(
                "{time} s: {found:?}, {expected:?}, refused {is_refused}, {most}"
            ));
            if self.is_synchronised {
                self.has_forgotten = false;
            }
            let is_right = match (found, expected) {
                // The one exception: the first synchronisation has no entry, so the chip still counts. The clock is no worse
                // than one that was never synchronised, and that one is trusted for as long as nobody steps it.
                (TrustReason::BatteryBackedClock, TrustReason::TooLongAgo) => self.has_forgotten,
                _ if self.has_forgotten => expected.is_trusted() || !found.is_trusted(),
                _ => found == expected,
            };
            assert!(is_right, "{:#?}", self.story);
        }
    }
}

/// After a kill the node can know less, and then it says no where the judge says yes. It never does so after a stop that the
/// store has taken. It says yes where the judge says no in one case, which `goes` names. That the system cannot say is no part
/// of a walk: when that change is lost, the clock counts as kept (`entries`).
#[test]
fn a_node_that_forgets_at_a_kill_never_trusts_a_clock_that_it_would_not_trust_otherwise() {
    for seed in 1..=WALKS {
        Walk::new(seed).goes();
    }
}
