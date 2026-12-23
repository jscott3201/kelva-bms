//! That every subsystem is given what was published, and that what is said of it is what it really runs.

mod log;
mod measured;
mod random;
mod start;
mod stored;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use kelva_base::id::DraftId;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};

use super::*;
use crate::draft::tests::Site;
use crate::plan::ToPublish;
use crate::plan::tests::{documents, pt};
use crate::publish::tests::stored::nobody_knows;
use crate::publish::tests::{past_the_subsystems, publisher};
use crate::publish::{LONGEST_PREPARE, Published, Refused, Request, Subsystem};
use crate::record::{GRANT, Record};
use crate::revision::tests::{by_hand, publish_on};
use crate::section::Section;

/// What a subsystem does with a revision. What it takes at once is the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Does {
    Refuses,
    Panics,
    /// It says nothing until the test lets it.
    Hangs,
}

/// A subsystem that does what a test wants, and knows what it really runs.
struct Scripted {
    name: &'static str,
    may_go_back: bool,
    carries_reachability: &'static [Record],
    /// By the number of the revision.
    does: Mutex<BTreeMap<u64, Does>>,
    let_go: Mutex<Receiver<Result<(), String>>>,
    is_hanging: AtomicBool,
    /// Every revision that it was given.
    given: Mutex<Vec<u64>>,
    runs: Mutex<Option<u64>>,
    file: PathBuf,
    /// Whether the store has ever said that it runs a revision before it did.
    was_ahead: AtomicBool,
    /// What happens when it is given one.
    meanwhile: Box<dyn Fn(u64) + Send + Sync>,
    /// What happens when it is asked whether it can take one.
    prepares: Box<dyn Fn() + Send + Sync>,
    /// What happens when it is asked whether it may go back.
    declares: Box<dyn Fn() + Send + Sync>,
}

impl Scripted {
    fn runs(&self) -> Option<u64> {
        *lock(&self.runs)
    }

    fn given(&self) -> Vec<u64> {
        lock(&self.given).clone()
    }

    fn is_hanging(&self) -> bool {
        self.is_hanging.load(Ordering::SeqCst)
    }
}

impl Subsystem for Scripted {
    fn name(&self) -> &'static str {
        self.name
    }

    fn prepare(&self, _: &ToPublish) -> Result<(), String> {
        (self.prepares)();
        Ok(())
    }

    fn apply(&self, revision: &Revision) -> Result<(), String> {
        let number = revision.digests.revision();
        lock(&self.given).push(number);
        (self.meanwhile)(number);
        let does = lock(&self.does).get(&number).copied();
        let said = match does {
            None => Ok(()),
            Some(Does::Refuses) => Err("no \u{202e}room".to_owned()),
            Some(Does::Panics) => panic!("a defect"),
            Some(Does::Hangs) => {
                self.is_hanging.store(true, Ordering::SeqCst);
                let said = lock(&self.let_go).recv();
                self.is_hanging.store(false, Ordering::SeqCst);
                let Ok(said) = said else {
                    // The test has ended, and its folder is gone.
                    return Err("nobody waits".to_owned());
                };
                said
            }
        };
        if row(&self.file, self.name).is_some_and(|row| row.revision == Some(number)) {
            self.was_ahead.store(true, Ordering::SeqCst);
        }
        if said.is_ok() {
            *lock(&self.runs) = Some(number);
        }
        said
    }

    fn may_go_back(&self) -> bool {
        (self.declares)();
        self.may_go_back
    }

    fn carries_reachability(&self) -> &'static [Record] {
        self.carries_reachability
    }
}

/// What a test has in the hand of a subsystem. One that hangs goes on when this goes.
struct Hand {
    part: Arc<Scripted>,
    lets_go: Sender<Result<(), String>>,
}

impl Hand {
    fn does(&self, revision: u64, does: Does) {
        lock(&self.part.does).insert(revision, does);
    }

    /// It takes this revision now, whatever it did with it before.
    fn takes(&self, revision: u64) {
        lock(&self.part.does).remove(&revision);
    }

    /// One that hangs says this now.
    fn says(&self, said: Result<(), &str>) {
        self.until_it_hangs();
        self.lets_go.send(said.map_err(str::to_owned)).unwrap();
        while self.part.is_hanging() {
            std::thread::yield_now();
        }
    }

    fn until_it_hangs(&self) {
        while !self.part.is_hanging() {
            std::thread::yield_now();
        }
    }
}

/// A subsystem that may go back and takes everything that it is not told to refuse.
fn part(site: &Site, name: &'static str) -> Hand {
    with(site, name, |_| {}, |_| {})
}

/// One that is other than that, and what happens whenever it is given a revision.
fn with(
    site: &Site,
    name: &'static str,
    is: impl FnOnce(&mut Scripted),
    meanwhile: impl Fn(u64) + Send + Sync + 'static,
) -> Hand {
    let (lets_go, let_go) = channel();
    let mut part = Scripted {
        name,
        may_go_back: true,
        carries_reachability: &[],
        does: Mutex::default(),
        let_go: Mutex::new(let_go),
        is_hanging: AtomicBool::new(false),
        given: Mutex::default(),
        runs: Mutex::new(None),
        file: site.folder.file(),
        was_ahead: AtomicBool::new(false),
        meanwhile: Box::new(meanwhile),
        prepares: Box::new(|| {}),
        declares: Box::new(|| {}),
    };
    is(&mut part);
    let part = Arc::new(part);
    Hand { part, lets_go }
}

/// One that says nothing of the revision `number` at a start, while the time goes on that it has for that.
fn hangs_at_a_start(site: &Site, name: &'static str, number: u64) -> Hand {
    let clock = site.clock.clone();
    let hand = with(
        site,
        name,
        |_| {},
        move |given| {
            if given == number {
                clock.advance(LONGEST_SILENCE);
            }
        },
    );
    hand.does(number, Does::Hangs);
    hand
}

/// A row of the table.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    revision: Option<u64>,
    goes_back_to: Option<u64>,
    gap: Option<(u64, String)>,
}

fn row(file: &std::path::Path, name: &str) -> Option<Row> {
    let reader = Connection::open(file).unwrap();
    let sql = "\
SELECT revision, goes_back_to, gap_revision, gap_reason FROM model_applied WHERE subsystem = ?";
    let number = |it: Option<i64>| it.map(|it| u64::try_from(it).unwrap());
    let row = reader.query_row(sql, [name], |row| {
        let gap = number(row.get(2)?).zip(row.get(3)?);
        let [revision, goes_back_to] = [number(row.get(0)?), number(row.get(1)?)];
        Ok(Row {
            revision,
            goes_back_to,
            gap,
        })
    });
    row.optional().unwrap()
}

/// A row that says that the subsystem runs this, with nothing in the way.
fn runs(revision: u64) -> Option<Row> {
    Some(Row {
        revision: Some(revision),
        goes_back_to: None,
        gap: None,
    })
}

/// A node with these subsystems.
struct Node {
    hands: Vec<Hand>,
    publisher: Publisher,
    applier: Applier,
}

fn try_start(site: &Site, hands: Vec<Hand>, head_by: HeadBy) -> Result<Node, NotStarted> {
    let parts = hands.iter();
    let parts = parts.map(|hand| Arc::clone(&hand.part) as Arc<dyn Subsystem>);
    let publisher = publisher(site, parts.collect());
    let store = Store::open(&site.folder.file()).unwrap();
    let applier = Applier::start(&publisher, &store, head_by)?;
    Ok(Node {
        hands,
        publisher,
        applier,
    })
}

fn node(site: &Site, hands: Vec<Hand>) -> Node {
    let node = try_start(site, hands, HeadBy::ADraft).unwrap();
    node.settles(site);
    node
}

impl Node {
    /// Steps until nobody has anything to say who does not hang or wait for the store. Then what is known of each
    /// subsystem, and what the store has of it, is what it really runs.
    fn settles(&self, site: &Site) {
        for _ in 0..10_000 {
            self.applier.step();
            let is_open = |(part, hand): (&Part, &Hand)| {
                let is_next = part.next().is_some() && part.paused_until.is_none();
                (is_next || part.has.is_some()) && !hand.part.is_hanging()
            };
            let work = lock(&self.applier.work);
            if !work.parts.iter().zip(&self.hands).any(is_open) {
                break;
            }
            drop(work);
            self.applier.wait(Duration::from_millis(1));
        }
        for (applied, Hand { part, .. }) in self.applier.applied().iter().zip(&self.hands) {
            let row = row(&site.folder.file(), part.name).unwrap();
            assert_eq!(applied.runs, part.runs(), "{}", part.name);
            assert_eq!(row.revision, part.runs(), "{}", part.name);
            let gap = applied.gap.as_ref();
            let gap = gap.map(|gap| (gap.revision, gap.why.code().to_owned()));
            assert_eq!(row.gap, gap, "{}", part.name);
            assert!(!part.was_ahead.load(Ordering::SeqCst), "{}", part.name);
        }
    }

    fn part(&self, at: usize) -> &Scripted {
        &self.hands[at].part
    }

    /// The gap of a subsystem, as its revision and the code of the reason.
    fn gap(&self, at: usize) -> Option<(u64, &'static str)> {
        let gap = self.applier.applied().swap_remove(at).gap;
        gap.map(|gap| (gap.revision, gap.why.code()))
    }

    /// Publishes another name for the point, and asks every subsystem before that.
    fn publishes(&self, site: &mut Site) -> Result<Published, Refused> {
        publish(&self.publisher, site)
    }

    /// The same without asking anybody.
    fn publishes_past_them(&self, site: &mut Site) -> u64 {
        let publisher = past_the_subsystems(&self.publisher, site);
        publish(&publisher, site).unwrap().revision.revision()
    }
}

/// A draft that gives the point a name that no other one has given it.
fn renames(site: &mut Site) -> DraftId {
    let head = site.writer.read(revision::head_record).unwrap();
    let next = head.map_or(1, |head| head.digests.revision() + 1);
    let open = "SELECT count(*) FROM model_draft";
    let count = |moment: &rusqlite::Transaction<'_>| {
        moment
            .query_row(open, [], |row| row.get::<_, u8>(0))
            .map_err(StoreError::from)
    };
    let number = site.writer.read(count).unwrap() + 1;
    let draft = site.open(number);
    let name = json!({ "name": format!("Fan {next} {number}") });
    site.change(draft, &json!([["point", pt(1), name]])).id
}

fn publish(publisher: &Publisher, site: &mut Site) -> Result<Published, Refused> {
    let draft = renames(site);
    let planned = publisher.plan(draft)?;
    publisher.publish(&Request {
        plan: planned.plan.token,
        by: &site.by().actor,
        summary: "Fan renamed",
        operation: None,
    })
}

fn fan(name: &str) -> Value {
    json!({ "point": { pt(1): { "name": name } } })
}

/// A site with so many revisions.
fn site_with(revisions: u64) -> Site {
    let mut site = Site::empty();
    for number in 0..revisions {
        let base = (number > 0).then_some(number);
        let name = format!("Fan {number}");
        publish_on(&mut site.writer, base, &documents(&fan(&name))).unwrap();
    }
    site
}

const MOMENT: Duration = Duration::from_millis(1);

#[test]
fn a_subsystem_that_cannot_take_a_revision_stays_and_takes_the_next_but_one_and_the_others_go_on() {
    let mut site = site_with(1);
    let node = node(&site, vec![part(&site, "points"), part(&site, "drivers")]);
    node.hands[1].does(2, Does::Refuses);
    assert!(node.publishes(&mut site).is_ok());
    let entries = site.entries();
    node.settles(&site);
    assert_eq!(
        [node.part(0).runs(), node.part(1).runs()],
        [Some(2), Some(1)]
    );
    // What a subsystem runs is in its row and in the log. The journal has the publish.
    assert_eq!(site.entries(), entries);
    assert_eq!([node.gap(0), node.gap(1)], [None, Some((2, "refused"))]);
    let gap = node.applier.applied().swap_remove(1).gap.unwrap();
    assert_eq!(gap.why.to_string(), "no \\u{202e}room");
    // The debug form goes into the log.
    assert!(!format!("{gap:?}").contains("room"), "{gap:?}");

    assert!(node.publishes(&mut site).is_ok());
    node.settles(&site);
    assert_eq!(
        [node.part(0).runs(), node.part(1).runs()],
        [Some(3), Some(3)]
    );
    assert_eq!(node.gap(1), None);
    assert_eq!(node.part(1).given(), [1, 2, 3]);
}

/// Nothing waits for the subsystem, neither the publish nor a step.
#[test]
fn one_that_hangs_is_a_gap_after_60_s_and_what_it_says_later_still_counts() {
    for (says, runs, gap) in [
        (Ok(()), Some(2), None),
        (Err("no room"), Some(1), Some((2, "refused"))),
    ] {
        let mut site = site_with(1);
        let node = node(&site, vec![part(&site, "points"), part(&site, "drivers")]);
        node.hands[1].does(2, Does::Hangs);
        assert!(node.publishes(&mut site).is_ok());
        node.settles(&site);
        assert_eq!(node.applier.step(), Some(LONGEST_SILENCE));
        site.clock.advance(LONGEST_SILENCE - MOMENT);
        assert_eq!(node.applier.step(), Some(MOMENT));
        assert_eq!([node.gap(0), node.gap(1)], [None, None]);
        site.clock.advance(MOMENT);
        // Nothing is due any more.
        assert_eq!(node.applier.step(), None);
        assert_eq!([node.gap(0), node.gap(1)], [None, Some((2, "no_answer"))]);
        assert_eq!(
            [node.part(0).runs(), node.part(1).runs()],
            [Some(2), Some(1)]
        );

        site.clock.advance(Duration::from_secs(3600));
        node.hands[1].says(says);
        node.settles(&site);
        assert_eq!((node.part(1).runs(), node.gap(1)), (runs, gap));
        assert_eq!(node.part(1).given(), [1, 2]);
    }
}

/// It is given the newest when it has answered. Until then one older head is in memory, and the others take each new one.
#[test]
fn one_that_hangs_leaves_out_what_is_published_meanwhile_but_for_the_newest() {
    let mut site = site_with(1);
    let node = node(&site, vec![part(&site, "points"), part(&site, "drivers")]);
    node.hands[0].does(2, Does::Hangs);
    assert!(node.publishes(&mut site).is_ok());
    node.settles(&site);
    site.clock.advance(Duration::from_secs(20));
    node.hands[1].does(5, Does::Hangs);
    for (number, are_held) in [(3, vec![2]), (4, vec![2]), (5, vec![2, 5])] {
        site.clock.advance(Duration::from_secs(10));
        assert_eq!(node.publishes_past_them(&mut site), number);
        node.settles(&site);
        assert_eq!(node.part(1).given().last(), Some(&number));
        let given = lock(&node.applier.work).given.clone();
        // It forgets those that nobody has any more.
        assert_eq!(given.len(), 2);
        let held: Vec<_> = given.iter().filter_map(Weak::upgrade).collect();
        let numbers: Vec<_> = held.iter().map(|it| it.digests.revision()).collect();
        assert_eq!(numbers, are_held);
        // What two of them have in common is there once.
        let mut access = held.iter().map(|it| it.document(Section::Access));
        let first = access.next().unwrap();
        assert!(access.all(|it| std::ptr::eq(it, first)));
    }
    node.hands[1].says(Ok(()));
    node.settles(&site);
    assert_eq!(node.part(0).given(), [1, 2]);
    // The time counts from the first that it has not answered, or many publishes would hide that it hangs.
    site.clock.advance(Duration::from_secs(10));
    node.applier.step();
    assert_eq!(node.gap(0), Some((2, "no_answer")));
    // And from the first after that, once it has.
    site.clock.advance(Duration::from_secs(10));
    node.hands[0].does(5, Does::Hangs);
    node.hands[0].says(Ok(()));
    node.settles(&site);
    assert_eq!((node.part(0).given(), node.gap(0)), (vec![1, 2, 5], None));
    assert_eq!(node.applier.step(), Some(Duration::from_secs(20)));
    site.clock.advance(Duration::from_secs(20));
    node.applier.step();
    assert_eq!(node.gap(0), Some((5, "no_answer")));
}

/// Whoever reads it sees how far behind it is, and each of them is a line in the log.
#[test]
fn the_gap_of_one_that_hangs_names_the_newest_revision_that_had_its_time() {
    let mut site = site_with(1);
    let node = node(&site, vec![part(&site, "points")]);
    node.hands[0].does(2, Does::Hangs);
    let publishes = |site: &mut Site| {
        node.publishes_past_them(site);
        node.settles(site);
    };
    let clock = site.clock.clone();
    let after = |seconds, gap| {
        clock.advance(Duration::from_secs(seconds));
        let next = node.applier.step();
        assert_eq!(node.gap(0), Some((gap, "no_answer")));
        next
    };
    publishes(&mut site);
    after(60, 2);
    publishes(&mut site);
    after(30, 2);
    publishes(&mut site);
    // The first of the two was published 60 s ago, and both are one.
    assert_eq!(after(30, 4), None);
    publishes(&mut site);
    assert_eq!(after(59, 4), Some(Duration::from_secs(1)));
    assert_eq!(after(1, 5), None);
    // That it cannot take the 2 is no news of the 5.
    node.hands[0].does(5, Does::Hangs);
    node.hands[0].says(Err("no room"));
    node.settles(&site);
    assert_eq!(
        (node.part(0).given(), node.gap(0)),
        (vec![1, 2, 5], Some((5, "no_answer")))
    );
    node.hands[0].says(Ok(()));
    node.settles(&site);
    assert_eq!((node.part(0).runs(), node.gap(0)), (Some(5), None));
}

/// It has no way to say what it runs then, and goes on with the one before as far as anybody knows.
#[test]
fn a_panic_is_a_gap_of_its_own_and_the_next_revision_is_given() {
    let mut site = site_with(1);
    let node = node(&site, vec![part(&site, "points"), part(&site, "drivers")]);
    node.hands[0].does(2, Does::Panics);
    assert!(node.publishes(&mut site).is_ok());
    node.settles(&site);
    assert_eq!([node.gap(0), node.gap(1)], [Some((2, "failed")), None]);
    assert!(node.publishes(&mut site).is_ok());
    node.settles(&site);
    assert_eq!((node.part(0).runs(), node.gap(0)), (Some(3), None));
}

#[test]
fn a_gap_is_tried_again_when_somebody_asks_and_never_by_itself() {
    let mut site = site_with(1);
    let node = node(&site, vec![part(&site, "points"), part(&site, "drivers")]);
    node.hands[0].does(2, Does::Refuses);
    assert!(node.publishes(&mut site).is_ok());
    node.settles(&site);
    for _ in 0..100 {
        site.clock.advance(Duration::from_secs(60));
        assert_eq!(node.applier.step(), None);
    }
    assert_eq!(node.part(0).given(), [1, 2]);

    node.applier.offer_again();
    node.settles(&site);
    assert_eq!(node.part(0).given(), [1, 2, 2]);
    assert_eq!(node.gap(0), Some((2, "refused")));
    node.hands[0].takes(2);
    node.applier.offer_again();
    node.settles(&site);
    assert_eq!((node.part(0).runs(), node.gap(0)), (Some(2), None));
    // Whoever runs it is not given it again.
    node.applier.offer_again();
    node.settles(&site);
    assert_eq!(node.part(1).given(), [1, 2]);
}

/// One of the two would change what the other looks at. A second one, which is asked meanwhile, lets the time go on that
/// both have.
#[test]
fn a_subsystem_that_hangs_with_a_revision_is_asked_nothing_and_refuses_every_publish_after_5_s() {
    let mut site = site_with(1);
    let clock = site.clock.clone();
    let slow = |it: &mut Scripted| it.prepares = Box::new(move || clock.advance(LONGEST_PREPARE));
    let hands = vec![part(&site, "points"), with(&site, "drivers", slow, |_| {})];
    let node = node(&site, hands);
    node.hands[0].does(2, Does::Hangs);
    node.publishes_past_them(&mut site);
    node.settles(&site);
    assert_eq!(
        node.publishes(&mut site).unwrap_err().to_string(),
        "the node cannot take the change:
  points: it is still at work on what it was asked or given before
  drivers: it has not answered in time"
    );
}

/// Somebody publishes twice in a row, and it comes to its boundary while the second one waits.
#[test]
fn a_publish_waits_for_a_subsystem_that_still_takes_the_one_before() {
    let mut site = site_with(1);
    let points = part(&site, "points");
    let lets_go = points.lets_go.clone();
    // The first one was found at work by the time that the second one is asked.
    let goes_on = |it: &mut Scripted| {
        it.prepares = Box::new(move || lets_go.send(Ok(())).unwrap());
    };
    let node = node(&site, vec![points, with(&site, "drivers", goes_on, |_| {})]);
    node.hands[0].does(2, Does::Hangs);
    node.publishes_past_them(&mut site);
    node.settles(&site);
    assert!(node.publishes(&mut site).is_ok());
    node.settles(&site);
    assert_eq!(node.part(0).given(), [1, 2, 3]);
}

/// Its silence of 60 s is a gap all the same, also when something is published meanwhile.
#[test]
fn a_subsystem_that_still_prepares_is_given_a_revision_when_it_has_answered() {
    let mut site = site_with(1);
    let node = node(&site, vec![part(&site, "points")]);
    let asked = &node.publisher.subsystems.as_ref().unwrap()[0];
    let still = asked.begins(publish::Work::Prepares);
    node.publishes_past_them(&mut site);
    assert_eq!(node.applier.step(), Some(PREPARES));
    site.clock.advance(LONGEST_SILENCE / 2);
    node.publishes_past_them(&mut site);
    assert_eq!(node.applier.step(), Some(PREPARES));
    site.clock.advance(LONGEST_SILENCE / 2);
    assert_eq!(node.applier.step(), Some(PREPARES));
    assert_eq!(node.gap(0), Some((3, "no_answer")));
    assert_eq!(node.part(0).given(), [1]);
    drop(still);
    node.settles(&site);
    assert_eq!((node.part(0).runs(), node.gap(0)), (Some(3), None));
}

/// The node gives it as soon as it can, because nobody has said no to it yet.
#[test]
fn what_could_not_be_given_is_tried_again_and_is_a_gap_after_60_s() {
    let no_thread: fn(&Node, &Site, bool) = |node, _, is_broken| {
        lock(&node.applier.work).start_one = if is_broken { |_, _| false } else { start };
    };
    let no_table: fn(&Node, &Site, bool) = |_, site, is_broken| {
        let mut names = ["model_section_document", "elsewhere"];
        if !is_broken {
            names.reverse();
        }
        by_hand(
            &site.folder,
            &format!("ALTER TABLE {} RENAME TO {}", names[0], names[1]),
        );
    };
    for breaks in [no_thread, no_table] {
        let mut site = site_with(1);
        let node = node(&site, vec![part(&site, "points")]);
        node.publishes_past_them(&mut site);
        breaks(&node, &site, true);
        for _ in 0..5 {
            assert_eq!(node.applier.step(), Some(TRY_AGAIN));
            assert_eq!(node.gap(0), None);
            site.clock.advance(TRY_AGAIN);
        }
        node.applier.step();
        site.clock.advance(TRY_AGAIN);
        node.applier.step();
        assert_eq!(node.gap(0), Some((2, "not_offered")));
        breaks(&node, &site, false);
        node.applier.step();
        assert_eq!(node.part(0).given(), [1]);
        site.clock.advance(TRY_AGAIN);
        // It has it now, and all of the time for it.
        node.hands[0].does(2, Does::Hangs);
        node.settles(&site);
        assert_eq!(node.applier.step(), Some(LONGEST_SILENCE));
        assert_eq!(node.gap(0), Some((2, "not_offered")));
        site.clock.advance(LONGEST_SILENCE);
        node.applier.step();
        assert_eq!(node.gap(0), Some((2, "no_answer")));
        node.hands[0].says(Ok(()));
        node.settles(&site);
        assert_eq!((node.part(0).runs(), node.gap(0)), (Some(2), None));
    }
}

#[test]
fn nobody_waits_for_the_next_try_of_the_node_after_a_publish_or_when_they_ask() {
    let publishes: fn(&Node, &mut Site) = |node, site| {
        node.publishes_past_them(site);
    };
    let asks: fn(&Node, &mut Site) = |node, _| node.applier.offer_again();
    for (does, runs) in [(publishes, 3), (asks, 2)] {
        let mut site = site_with(1);
        let node = node(&site, vec![part(&site, "points")]);
        node.publishes_past_them(&mut site);
        let starts = |it: Starts| lock(&node.applier.work).start_one = it;
        starts(|_, _| false);
        assert_eq!(node.applier.step(), Some(TRY_AGAIN));
        starts(start);
        assert_eq!(node.applier.step(), Some(TRY_AGAIN));
        does(&node, &mut site);
        node.settles(&site);
        assert_eq!(node.part(0).runs(), Some(runs));
    }
}

/// The store cannot read the one that the first goes back to. The others go back to theirs.
#[test]
fn a_revision_that_cannot_be_read_keeps_back_only_those_who_are_to_take_it() {
    let mut site = site_with(1);
    let first = node(&site, vec![part(&site, "points"), part(&site, "drivers")]);
    first.hands[0].does(2, Does::Refuses);
    assert!(first.publishes(&mut site).is_ok());
    first.settles(&site);
    drop(first);
    publish_on(&mut site.writer, Some(2), &documents(&fan("Blower"))).unwrap();
    // Neither takes anything at first, and each knows where to go back to.
    let hands = ["points", "drivers"].map(|name| {
        let hand = part(&site, name);
        (1..4).for_each(|it| hand.does(it, Does::Refuses));
        hand
    });
    let node = node(&site, hands.into());
    let cannot_read = "\
ALTER TABLE model_section_document RENAME TO elsewhere;
CREATE VIEW model_section_document AS SELECT digest,
    CASE WHEN document LIKE '%Fan 0%' THEN json('{') ELSE document END AS document FROM elsewhere";
    by_hand(&site.folder, cannot_read);
    for (hand, before) in node.hands.iter().zip([1, 2]) {
        hand.does(3, Does::Hangs);
        hand.takes(before);
    }
    node.applier.offer_again();
    node.settles(&site);
    node.hands[0].says(Err("no"));
    node.settles(&site);
    assert_eq!(node.applier.step(), Some(TRY_AGAIN));
    node.hands[1].says(Err("no"));
    node.settles(&site);
    assert_eq!([node.part(0).runs(), node.part(1).runs()], [None, Some(2)]);
}

/// That does not pass by itself, so nothing waits for it.
#[test]
fn a_revision_that_somebody_has_altered_is_given_to_nobody() {
    let mut site = site_with(1);
    let node = node(&site, vec![part(&site, "points")]);
    node.publishes_past_them(&mut site);
    by_hand(
        &site.folder,
        "UPDATE model_section_document SET document = '{ }'",
    );
    assert_eq!(node.applier.step(), None);
    node.settles(&site);
    assert_eq!(node.gap(0), Some((2, "not_offered")));
    assert_eq!(
        (node.part(0).runs(), node.part(0).given()),
        (Some(1), vec![1])
    );
}

/// The commit has failed and nobody knows how far it came, or its answer is lost.
#[test]
fn a_publish_of_which_nobody_knows_is_applied_when_it_is_stored() {
    let mut site = site_with(1);
    let node = node(&site, vec![part(&site, "points")]);
    let unsure = |site: &mut Site| {
        let [fails, goes] = nobody_knows("model_revision");
        by_hand(&site.folder, &fails);
        let refused = node.publishes(site);
        assert!(matches!(refused, Err(Refused::NotKnown(_))), "{refused:?}");
        by_hand(&site.folder, &goes);
    };
    unsure(&mut site);
    assert_eq!(node.applier.step(), None);
    assert_eq!(node.part(0).given(), [1]);

    unsure(&mut site);
    // It was stored, and cannot be looked up at first.
    publish_on(&mut site.writer, Some(1), &documents(&fan("Blower"))).unwrap();
    by_hand(
        &site.folder,
        "ALTER TABLE model_revision RENAME TO elsewhere",
    );
    assert_eq!(node.applier.step(), Some(TRY_AGAIN));
    by_hand(
        &site.folder,
        "ALTER TABLE elsewhere RENAME TO model_revision",
    );
    site.clock.advance(TRY_AGAIN);
    node.settles(&site);
    assert_eq!((node.part(0).runs(), node.gap(0)), (Some(2), None));
}

/// The files are gone when the commit ends. What the applier has open still has the head that nobody opens again.
#[test]
fn a_publish_into_files_that_are_gone_is_applied_to_nobody_until_they_are_back() {
    let mut site = site_with(1);
    let node = node(&site, vec![part(&site, "points")]);
    publish_on(&mut site.writer, Some(1), &documents(&fan("Blower"))).unwrap();
    let file = site.folder.file().display().to_string();
    let moves = |from: &str, to: &str| {
        for end in ["", "-wal", "-shm"] {
            std::fs::rename(format!("{file}{from}{end}"), format!("{file}{to}{end}")).unwrap();
        }
    };
    moves("", ".away");
    let now = || site.clock.clock().now().monotonic();
    node.applier.told.published(None, now());
    assert_eq!(node.applier.step(), Some(TRY_AGAIN));
    assert_eq!(node.part(0).given(), [1]);
    moves(".away", "");
    site.clock.advance(TRY_AGAIN);
    node.settles(&site);
    assert_eq!(node.part(0).runs(), Some(2));
}

/// Neither changes what is known: a publish that is not stored for sure, news of an older revision, and an answer of a
/// thread that an applier has left behind that is gone.
#[test]
fn nothing_comes_of_what_is_no_news() {
    let mut site = site_with(2);
    let node = node(&site, vec![part(&site, "points")]);
    let refuses = "\
CREATE TRIGGER refuses BEFORE INSERT ON model_revision BEGIN SELECT RAISE(ABORT, 'no'); END";
    by_hand(&site.folder, refuses);
    assert!(node.publishes(&mut site).is_err());
    assert!(node.applier.told.take().published.is_none());
    by_hand(&site.folder, "DROP TRIGGER refuses");

    let now = site.clock.clock().now().monotonic();
    node.applier.told.published(Some(1), now);
    node.settles(&site);
    assert_eq!(node.part(0).given(), [2]);

    node.hands[0].does(3, Does::Hangs);
    node.publishes_past_them(&mut site);
    node.settles(&site);
    let (at, revision) = (0, 2);
    let answer = Err(NotTaken::Failed);
    node.applier.told.answered(Answered {
        at,
        revision,
        answer,
    });
    node.applier.step();
    assert_eq!(
        (node.gap(0), lock(&node.applier.work).parts[0].has),
        (None, Some(3))
    );
}

/// Nothing in the node reads it yet, so this is all that there is to hold.
#[test]
fn a_subsystem_declares_which_records_it_takes_that_carry_how_people_reach_the_node() {
    let site = site_with(1);
    let listens = |it: &mut Scripted| it.carries_reachability = &[GRANT];
    let hands = vec![part(&site, "points"), with(&site, "api", listens, |_| {})];
    let node = node(&site, hands);
    let these = node.publisher.subsystems.as_ref().unwrap().iter();
    let declared: Vec<_> = these
        .map(|it| it.subsystem.carries_reachability())
        .collect();
    assert_eq!(declared, [&[][..], &[GRANT]]);
}

#[test]
fn a_node_in_which_nothing_runs_has_nothing_to_apply() {
    let site = site_with(1);
    let publisher = past_the_subsystems(&publisher(&site, vec![part(&site, "points").part]), &site);
    let store = Store::open(&site.folder.file()).unwrap();
    let refused = Applier::start(&publisher, &store, HeadBy::ADraft).err();
    assert_eq!(refused, Some(NotStarted::NothingRuns));
}
