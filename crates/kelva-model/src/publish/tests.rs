//! That nothing is published but what was planned, and only when every subsystem has said that it can take it.

mod difference;
mod filled;
mod last_change;
mod lock_time;
mod memory;
mod moving;
mod node_file;
mod place;
mod prepare;
mod random;
mod rolled_back;
pub(crate) mod stored;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

use super::*;
use crate::draft::State;
use crate::draft::tests::{Site, id};
use crate::plan::HeadRef;
use crate::plan::tests::{RULES, documents, grant, gt, pt};
use crate::record::Record;
use crate::revision::tests::{build, publish_on};

type Says = Box<dyn Fn(&ToPublish) -> Result<(), String> + Send + Sync>;

/// A subsystem that says what a test wants.
struct Part(&'static str, Says);

impl Subsystem for Part {
    fn name(&self) -> &'static str {
        self.0
    }

    fn prepare(&self, what: &ToPublish) -> Result<(), String> {
        self.1(what)
    }

    /// Nothing is applied in these tests.
    fn apply(&self, _: &revision::Revision) -> Result<(), String> {
        Err("it only prepares".to_owned())
    }

    fn may_go_back(&self) -> bool {
        false
    }

    fn carries_reachability(&self) -> &'static [Record] {
        &[]
    }
}

fn part(
    name: &'static str,
    says: impl Fn(&ToPublish) -> Result<(), String> + Send + Sync + 'static,
) -> Arc<dyn Subsystem> {
    Arc::new(Part(name, Box::new(says)))
}

/// Something that happens while a subsystem is asked.
type Does = Box<dyn FnOnce() + Send>;

/// A subsystem that says yes, and does the first of these the first time that it is asked, and so on. It counts how
/// often that is.
fn meanwhile(does: Vec<Does>) -> (Arc<dyn Subsystem>, Arc<AtomicUsize>) {
    let asked = Arc::new(AtomicUsize::new(0));
    let (count, does) = (Arc::clone(&asked), Mutex::new(does.into_iter()));
    let part = part("points", move |_| {
        count.fetch_add(1, Ordering::SeqCst);
        let next = does.lock().unwrap().next();
        next.into_iter().for_each(|it| it());
        Ok(())
    });
    (part, asked)
}

fn writer(file: PathBuf) -> Writer {
    Store::open(&file).unwrap().writer(&SHAPES).unwrap()
}

/// Somebody else who publishes a head with these records.
fn publishes(site: &Site, records: Value) -> Does {
    let file = site.folder.file();
    Box::new(move || {
        let mut writer = writer(file);
        let head = writer.read(revision::head_record).unwrap();
        let head = head.map(|head| head.digests.revision());
        publish_on(&mut writer, head, &documents(&records)).unwrap();
    })
}

pub(crate) fn publisher(site: &Site, parts: Vec<Arc<dyn Subsystem>>) -> Publisher {
    let store = Store::open(&site.folder.file()).unwrap();
    let running = Subsystems::Running(parts);
    let (clock, stamps) = (site.clock.clock(), site.stamps.clone());
    let publisher = Publisher::new(&store, running, clock, stamps, build());
    Publisher {
        rules: RULES,
        ..publisher.unwrap()
    }
}

/// The same one, for a publish that asks none of the subsystems. Whoever applies what it publishes hears of it.
pub(crate) fn past_the_subsystems(publisher: &Publisher, site: &Site) -> Publisher {
    Publisher {
        subsystems: None,
        told: Arc::clone(&publisher.told),
        ..willing(site)
    }
}

/// One of which every subsystem can take everything.
pub(crate) fn willing(site: &Site) -> Publisher {
    publisher(site, vec![part("points", |_| Ok(()))])
}

impl Publisher {
    /// Publishes what this plan names, as the person of the tests.
    fn publishes(&self, site: &Site, plan: &Planned) -> Result<Published, Refused> {
        self.publish(&Request {
            plan: plan.plan.token,
            by: PublishedBy::Actor(&site.by().actor),
            summary: "Fans renamed",
            operation: Some("draft.publish"),
        })
    }
}

/// A site with a point, and a draft that gives it another name.
fn renamed() -> (Site, DraftId) {
    renamed_by(&Site::by)
}

/// The same, in a draft that this one has opened.
fn renamed_by(who: &dyn Fn(&Site) -> draft::By) -> (Site, DraftId) {
    let mut site = Site::empty();
    site.head(None, &fan());
    let by = who(&site);
    let draft = site.opens(1, &by);
    let draft = site.change(draft, &json!([["point", pt(1), { "name": "Blower" }]]));
    (site, draft.id)
}

fn fan() -> Value {
    json!({ "point": { pt(1): { "name": "Fan" } } })
}

/// What the head has in each section, and what names it.
fn head(site: &mut Site) -> (HeadRef, Vec<crate::document::SectionDocument>) {
    let head = site.writer.read(revision::head).unwrap().unwrap();
    let documents = crate::section::Section::ALL.map(|section| head.document(section).clone());
    (HeadRef::from(&head.digests), documents.into())
}

fn state(site: &mut Site, draft: DraftId) -> State {
    let draft = site.writer.read(|moment| draft::read(moment, draft));
    draft.unwrap().state
}

#[test]
fn a_publish_spans_sections_and_says_what_it_does_to_each_row() {
    let (mut site, draft) = renamed();
    let changes = json!([
        ["point", pt(2), { "name": "Pump" }],
        ["point_meaning", pt(1), { "class": "Fan" }],
        ["role", "operator", { "rights": ["read"] }],
        ["grant", gt(1), grant(Some("operator"))],
    ]);
    let at = site.writer.read(|moment| draft::read(moment, draft));
    let at = site.change(at.unwrap().at, &changes);
    let parts = ["points", "drivers"].map(|name| part(name, |_| Ok(())));
    let publisher = publisher(&site, parts.into());
    let planned = publisher.plan(draft).unwrap();
    let answers = planned.answers.as_deref().unwrap();
    assert!(answers.iter().all(|it| it.answer.is_ok()));
    let published = publisher.publishes(&site, &planned).unwrap();
    assert_eq!(published.prepared, Some(vec!["points", "drivers"]));

    let (named, sections) = head(&mut site);
    assert_eq!(named, HeadRef::from(&published.revision));
    assert_eq!(named.revision, 2);
    let expected = json!({
        "point": { pt(1): { "name": "Blower" }, pt(2): { "name": "Pump" } },
        "point_meaning": { pt(1): { "class": "Fan" } },
        "role": { "operator": { "rights": ["read"] } },
        "grant": { gt(1): grant(Some("operator")) },
    });
    assert_eq!(sections, documents(&expected));
    assert_eq!(state(&mut site, draft), State::Published(2));

    let classes = published.what.rows.iter();
    let classes = classes.map(|(row, classes)| format!("{} {classes:?}", row.record));
    let expected = [
        r#"grant {"authority"}"#,
        r#"point {"label"}"#,
        r#"point {"additive"}"#,
        r#"point_meaning {"additive"}"#,
        r#"role {"authority"}"#,
    ];
    assert_eq!(classes.collect::<Vec<_>>(), expected);
    let token = planned.plan.token;
    let (kind, subject, body) = site.entries().pop().unwrap();
    assert_eq!(kind, "model.revision.published");
    assert_eq!(subject, draft.to_string());
    let expected = json!({
        "draft_revision": at.revision,
        "site_revision": 2,
        "digest": named.digest.to_string(),
        "changes": token.changes.to_string(),
        "classes": { "additive": 2, "authority": 2, "label": 1 },
        "prepared": ["points", "drivers"],
    });
    assert_eq!(body, expected);
    assert_eq!(site.first_page(draft).altered, None);
}

/// The answer did not come back to whoever asked. They ask again, and nothing is published twice.
#[test]
fn a_publish_that_is_asked_for_again_names_the_revision_that_it_was() {
    let (mut site, draft) = renamed();
    let publisher = willing(&site);
    let planned = publisher.plan(draft).unwrap();
    assert!(publisher.publishes(&site, &planned).is_ok());
    let before = site.everything();
    let published = DraftRefused::NotOpen(State::Published(2));
    let refused = Refused::Plan(PlanRefused::Draft(published));
    assert_eq!(publisher.publishes(&site, &planned), Err(refused));
    assert_eq!(head(&mut site).0.revision, 2);
    assert_eq!(site.everything(), before);
}

/// A plan with a finding, one that changes nothing, and one of which only a part is here.
#[test]
fn nobody_is_asked_about_what_cannot_be_published() {
    let (mut site, _) = renamed();
    let (part, asked) = meanwhile(Vec::new());
    let publisher = publisher(&site, vec![part]);
    let [nameless, back] = [2, 3].map(|number| site.open(number));
    site.change(nameless, &json!([["point", pt(1), {}]]));
    let back = site.change(back, &json!([["point", pt(1), null]]));
    site.take_back(back, 1);
    let filler = site.opens_to_fill(4, 2).unwrap();
    let _more = site.fills(filler, 5..6).unwrap();
    for draft in [nameless.id, back.id, id(4)] {
        let planned = publisher.plan(draft).unwrap();
        assert_eq!(planned.answers, None);
        let refused = publisher.publishes(&site, &planned);
        assert!(matches!(refused, Err(Refused::Plan(_))), "{refused:?}");
    }
    assert_eq!(asked.load(Ordering::SeqCst), 0);
}

#[test]
fn a_node_that_runs_has_subsystems_and_each_has_a_name_of_its_own() {
    let site = Site::empty();
    let refused = |names: Vec<&'static str>| {
        let store = Store::open(&site.folder.file()).unwrap();
        let parts = names.into_iter().map(|name| part(name, |_| Ok(())));
        let running = Subsystems::Running(parts.collect());
        let (clock, stamps) = (site.clock.clock(), site.stamps.clone());
        Publisher::new(&store, running, clock, stamps, build()).err()
    };
    assert_eq!(refused(vec![]), Some(NotAPublisher::Count(0)));
    let many = vec!["points"; MOST_SUBSYSTEMS + 1];
    assert_eq!(refused(many), Some(NotAPublisher::Count(65)));
    let twice = vec!["points", "drivers", "points"];
    assert_eq!(refused(twice), Some(NotAPublisher::Name("points")));
    let two_lines = vec!["points", "the\ndrivers"];
    let why = refused(two_lines).unwrap();
    assert_eq!(
        why.to_string(),
        r#""the\ndrivers" is no name of one subsystem"#
    );
    assert_eq!(refused(vec!["points", "drivers"]), None);
}

/// The start of the node, before anything runs with what it publishes.
#[test]
fn a_publish_while_nothing_runs_says_that_nobody_was_asked() {
    let (mut site, draft) = renamed();
    let publisher = Publisher {
        subsystems: None,
        ..willing(&site)
    };
    let planned = publisher.plan(draft).unwrap();
    assert_eq!(planned.answers, None);
    let published = publisher.publishes(&site, &planned).unwrap();
    assert_eq!(published.prepared, None);
    let (_, _, body) = site.entries().pop().unwrap();
    assert_eq!(body["prepared"], Value::Null);
    assert_eq!(head(&mut site).0.revision, 2);
}
