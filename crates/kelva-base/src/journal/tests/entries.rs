//! What an entry may be, and what it keeps to itself.

use std::fs;
use std::panic::catch_unwind;
use std::path::{Path, PathBuf};

use super::*;
use crate::id::kind::Point;
use crate::id::{AgentId, ApplicationId, EntityKind, PersonId};

/// So many ids of points, none of them twice.
fn points(count: usize) -> Vec<Subject> {
    let made = |number| UNIX_EPOCH + Duration::from_millis(number);
    let point = |number| Id::<Point>::mint(made(number), [1; 10]).unwrap();
    (1..)
        .take(count)
        .map(|number| Subject::of(point(number)))
        .collect()
}

/// A body of so many bytes as JSON, in letters of two bytes.
fn body(bytes: usize) -> Json {
    let letters = bytes - 2;
    json!("ü".repeat(letters / 2) + &"x".repeat(letters % 2))
}

#[test]
fn an_entry_at_both_of_its_caps_is_stored_and_one_past_either_is_refused() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let stamps = stamps().1;
    let act = |length, count| Act {
        others: points(count),
        ..act(&stamps, body(length))
    };
    let fits = Entry::of(act(16_384, 1_024)).unwrap();
    assert_eq!(writer.change(|change| append(change, &fits)), Ok(1));
    assert_eq!(checked(&folder), [(1, body(16_384))]);
    let reader = plain(&folder);
    assert_eq!(others(&reader, 1), points(1_024));

    let kind = "base.example.seen";
    for (length, count, cap, found, words) in [
        (
            16_385,
            1_024,
            Cap::Body,
            16_385,
            "16385 bytes in its body, and at most 16384",
        ),
        (
            1_000_000,
            0,
            Cap::Body,
            1_000_000,
            "1000000 bytes in its body",
        ),
        (
            16_384,
            1_025,
            Cap::Others,
            1_025,
            "1025 ids beside its subject, and at most 1024",
        ),
    ] {
        let refused = Entry::of(act(length, count)).unwrap_err();
        assert_eq!(refused, NotAnEntry::TooBig { kind, cap, found });
        let said = refused.to_string();
        assert!(said.contains(words) && said.contains(kind), "{said}");
    }
}

/// The caps count what is stored.
#[test]
fn an_id_counts_once_and_not_when_it_is_the_subject() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let entry = altered(|act| {
        act.others = points(1_024);
        act.others.reverse();
        act.others.extend(points(1_024));
        act.others.push(act.subject.clone());
    });
    let entry = entry.unwrap();
    writer.change(|change| append(change, &entry)).unwrap();
    checked(&folder);
    assert_eq!(others(&plain(&folder), 1), points(1_024));
}

#[test]
fn a_kind_is_three_words_and_every_code_is_written_as_one() {
    for kind in ["a.b.c", "points.claim.placed", "node.process_2.x_9"] {
        assert_eq!(EntryKind::listed(kind).name(), kind);
    }
    for kind in [
        "",
        "points",
        "points.claim",
        "points.claim.placed.now",
        "points..placed",
        ".claim.placed",
        "points.claim.",
        "points.claim.Placed",
        "points.claim.pla ced",
        "points.claim.9",
        "points.claim._x",
        "points.claim.plac\u{e9}",
        "points.claim.placed\n",
    ] {
        assert!(!entry::is_kind(kind), "{kind:?}");
        // In the list of a crate that is an error of the compiler.
        assert!(catch_unwind(|| EntryKind::listed(kind)).is_err());
    }
    for (refused, what) in [
        (altered(|act| act.operation = Some("")), "operation"),
        (
            altered(|act| act.outcome = Some(Outcome::Failed(""))),
            "reason",
        ),
    ] {
        let kind = "base.example.seen";
        assert_eq!(refused.unwrap_err(), NotAnEntry::NoCode { kind, what });
    }
}

/// A key of a map that is no text.
#[test]
fn a_body_that_is_no_json_is_refused() {
    let body = std::collections::BTreeMap::from([((1, 2), 3)]);
    let refused = entry::json("base.example.seen", &body);
    assert_eq!(refused, Err(NotAnEntry::NoJson("base.example.seen")));
}

/// They are in every entry about such a thing, so a kind whose name changes keeps its word.
#[test]
fn the_word_for_the_kind_of_an_id_never_changes() {
    let words = "site building space equipment equipment_group point proposed_fact node driver_network field_device \
                 program_record binding deployment person agent node_service outside_application grant token secret \
                 draft journal schedule calendar claim alarm alarm_rule alarm_class fault_case work_item proposal demand_event";
    let kinds = EntityKind::ALL.iter().map(|kind| {
        let id = crate::id::EntityId::mint(*kind, UNIX_EPOCH, [1; 10]).unwrap();
        Subject::of(id).kind().to_owned()
    });
    assert_eq!(kinds.collect::<Vec<_>>().join(" "), words);
}

#[test]
fn a_record_without_an_id_is_named_by_its_parent_and_its_number() {
    let case: crate::id::FaultCaseId = id(1);
    let episode = Subject::part(case, 3, PartKind::FaultEpisode);
    assert_eq!(episode.id(), format!("{case}/3"));
    assert_eq!(episode.kind(), "fault_episode");
}

/// Everybody who can act, with what the store has of each.
#[test]
fn each_actor_says_who_it_was_and_how_that_is_known() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let (person, agent): (PersonId, AgentId) = (id(1), id(2));
    let (application, service): (ApplicationId, ServiceId) = (id(3), id(4));
    let name = || Name::new("Ada").unwrap();
    let signed_in = |id, name| Actor {
        who: Who::Person { id, name },
        session: Some(Mark::new("session-1").unwrap()),
        origin: Some(Personal::new(Mark::new("192.0.2.7").unwrap())),
    };
    let of_agent = |id, name, sponsor| Who::Agent { id, name, sponsor }.into();
    let of_application = |id, name| Who::Application { id, name }.into();
    let of_service = |service, id| Who::Service { service, id }.into();
    let actors: [(Actor, String); 7] = [
        (
            signed_in(person, name()),
            format!("person {person} Ada - session-1 192.0.2.7 signed_in"),
        ),
        (
            Who::PersonAsNamed(name()).into(),
            "person - Ada - - - given_by_caller".to_owned(),
        ),
        (
            of_agent(agent, name(), Some(person)),
            format!("agent {agent} Ada {person} - - signed_in"),
        ),
        (
            of_agent(agent, name(), None),
            format!("agent {agent} Ada - - - signed_in"),
        ),
        (
            of_application(application, name()),
            format!("application {application} Ada - - - signed_in"),
        ),
        (
            of_service(NodeService::Node, service),
            format!("node_service {service} Node - - - own"),
        ),
        (
            Who::AtTheDevice.into(),
            "at_the_device - - - - - -".to_owned(),
        ),
    ];
    let (actors, expected): (Vec<_>, Vec<_>) = actors.into_iter().unzip();
    for (actor, expected) in actors.into_iter().zip(&expected) {
        let words = actor.words();
        let ActorWords { kind, .. } = &words;
        let raw = |word: &Option<Personal<String>>| Some(word.as_ref()?.reveal_personal().clone());
        let others = [
            words.id.clone(),
            raw(&words.name),
            words.sponsor.clone(),
            words.session.clone(),
            raw(&words.origin),
            words.known.clone(),
        ];
        let others = others.map(|word| word.unwrap_or("-".to_owned())).join(" ");
        assert_eq!(&format!("{kind} {others}"), expected);
        // Another table keeps exactly these, and says nothing of what is missing.
        let kept = actor.to_stored();
        assert!(!kept.reveal_personal().contains("null"));
        assert_eq!(
            ActorWords::from_stored(kept.reveal_personal()).unwrap(),
            words
        );
        let shown = format!("{words:?} {actor:?} {actor:#?} {kept:?}");
        for hidden in ["Ada", "192.0.2.7"] {
            assert!(!shown.contains(hidden), "{shown}");
        }
        let entry = altered(|act| act.actor = actor).unwrap();
        writer.change(|change| append(change, &entry)).unwrap();
    }
    checked(&folder);
    let stored = "SELECT concat_ws(' ', actor_kind, ifnull(actor, '-'), ifnull(actor_name, '-'), \
                  ifnull(actor_sponsor, '-'), ifnull(actor_session, '-'), ifnull(actor_origin, '-'), \
                  ifnull(actor_known, '-')) FROM base_journal ORDER BY sequence";
    assert_eq!(ask(&folder, stored), expected);
}

/// Damage can give it another id, and somebody else can have the same name.
#[test]
fn a_part_of_the_node_is_known_by_its_kind_and_its_name_whatever_id_it_has() {
    for service in NodeService::ALL {
        let (one, other, name) = (id(1), id(2), Name::new(service.name()).unwrap());
        let person = Actor::from(Who::Person { id: id(1), name });
        let parts = [one, other].map(|id| Actor::from(Who::Service { service, id }));
        assert_eq!(parts.map(|it| it.words().service()), [Some(service); 2]);
        assert_eq!(person.words().service(), None);
    }
}

/// The text of another table is not in the hash of any entry, so whatever the node cannot have written there is refused.
#[test]
fn a_stored_actor_that_the_node_cannot_have_written_is_refused() {
    let (person, agent): (PersonId, AgentId) = (id(1), id(2));
    let name = Name::new(&"\"".repeat(256)).unwrap();
    let mark = Some(Mark::new(&"\\".repeat(64)).unwrap());
    let longest = Actor {
        who: Who::Agent {
            id: agent,
            name,
            sponsor: Some(person),
        },
        session: mark.clone(),
        origin: mark.map(Personal::new),
    };
    let stored = longest.to_stored();
    let stored = stored.reveal_personal();
    assert!(
        stored.len() <= ActorWords::LONGEST_STORED,
        "{}",
        stored.len()
    );
    assert_eq!(ActorWords::from_stored(stored), Ok(longest.words()));

    let ada = format!(r#"{{"id":"{person}","kind":"person","known":"signed_in","name":"Ada"}}"#);
    assert!(ActorWords::from_stored(&ada).is_ok());
    let with = |from: &str, to: &str| {
        assert!(ada.contains(from), "{from}");
        ada.replace(from, to)
    };
    // Only an agent is somebody's, and that is a person.
    let of = |kind, id: &str, sponsor: &str| {
        let who = format!(r#""id":"{id}","kind":"{kind}","known":"signed_in","name":"Ada""#);
        format!(r#"{{{who},"sponsor":"{sponsor}"}}"#)
    };
    let (sponsor, agent_id) = (person.to_string(), agent.to_string());
    assert!(ActorWords::from_stored(&of("agent", &agent_id, &sponsor)).is_ok());
    let service: ServiceId = id(3);
    let service = |name| {
        format!(r#"{{"id":"{service}","kind":"node_service","known":"own","name":"{name}"}}"#)
    };
    assert!(ActorWords::from_stored(&service("Node")).is_ok());
    let person = format!(r#""id":"{person}","#);
    let altered = [
        // This build has no such part.
        service("Boiler"),
        of("person", &sponsor, &sponsor),
        of("agent", &agent_id, &agent_id),
        // Nobody is so.
        with(r#""kind":"person""#, r#""kind":"ghost""#),
        with(r#""kind":"person","#, ""),
        with(r#""kind":"person""#, r#""kind":"agent""#),
        with(r#""kind":"person""#, r#""kind":"node_service""#),
        with(r#""kind":"person""#, r#""kind":"at_the_device""#),
        with("signed_in", "given_by_caller"),
        with("signed_in", "own"),
        with("signed_in", "guessed"),
        with(r#""known":"signed_in","#, ""),
        with(&person, ""),
        with(&person, r#""id":"us_1","#),
        with(r#","name":"Ada""#, ""),
        with(r#""name":"Ada""#, r#""name":["Ada"]"#),
        with("Ada", ""),
        with("Ada", "Ada\\nLovelace"),
        with("Ada", "Ada\u{202e}ecalevoL"),
        with("Ada", &"A".repeat(257)),
        with(r#""Ada""#, r#""Ada","session":"""#),
        with(r#""Ada""#, r#""Ada","origin":"a b""#),
        with(r#""Ada""#, &format!(r#""Ada","sponsor":"{agent}""#)),
        r#"{"kind":"at_the_device","name":"Ada"}"#.to_owned(),
        // It says the same, and the node would not have written it so.
        with(r#""Ada""#, r#""Ada","origin":null"#),
        with(r#""Ada""#, r#""Ada","title":"Countess""#),
        with(r#""Ada""#, r#""Ada","name":"Ada""#),
        with(r#"{"id""#, r#"{ "id""#),
        with("Ada", "\\u0041da"),
        r#"{"known":"given_by_caller","kind":"person","name":"Ada"}"#.to_owned(),
        // It is no such object at all.
        String::new(),
        "Ada".to_owned(),
        r#""Ada""#.to_owned(),
        r#"["Ada"]"#.to_owned(),
        ada[..ada.len() - 1].to_owned(),
        "[".repeat(ActorWords::LONGEST_STORED),
        format!("{ada}{}", " ".repeat(ActorWords::LONGEST_STORED)),
    ];
    for text in altered {
        let refused = ActorWords::from_stored(&text).unwrap_err();
        assert_eq!(refused, NotAnActor, "{text}");
        assert!(!format!("{refused} {refused:?}").contains("Ada"));
    }
}

/// Every outcome, and the reason of those that have one.
#[test]
fn an_act_that_could_be_refused_says_what_came_of_it() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let outcomes = [
        (None, "- -"),
        (Some(Outcome::Applied), "applied -"),
        (Some(Outcome::Shadowed), "shadowed -"),
        (Some(Outcome::Refused("not_finite")), "refused not_finite"),
        (Some(Outcome::Failed("no_answer")), "failed no_answer"),
        (Some(Outcome::Unknown), "unknown -"),
    ];
    for (outcome, _) in outcomes {
        let entry = altered(|act| act.outcome = outcome).unwrap();
        writer.change(|change| append(change, &entry)).unwrap();
    }
    let stored = "SELECT concat_ws(' ', ifnull(outcome, '-'), ifnull(reason, '-')) FROM base_journal \
                  ORDER BY sequence";
    assert_eq!(ask(&folder, stored), outcomes.map(|(_, expected)| expected));
}

/// The list of the note. `sequence` is the primary key, which SQLite never leaves empty.
#[test]
fn only_what_the_note_lists_may_be_missing_in_the_table() {
    let folder = Folder::new();
    let (_store, _writer) = open(&folder);
    let optional =
        "SELECT name FROM pragma_table_info('base_journal') WHERE \"notnull\" = 0 AND pk = 0";
    let expected = "start source_utc_us operation actor actor_name actor_sponsor actor_session actor_origin \
                    actor_known outcome reason";
    assert_eq!(ask(&folder, optional).join(" "), expected);
}

#[test]
fn a_name_and_a_mark_are_bounded_and_have_something_to_see() {
    for good in [&*"ü".repeat(128), "👨\u{200D}🔧", "Ada \u{FFFD}L.", "-"] {
        assert_eq!(Name::new(good).unwrap().reveal_personal(), good);
    }
    let unseen = ["", " ", "\u{200D}", "\u{FFFD}", "\u{3164}"];
    let not_safe = ["Ada\0", "Ada\u{85}", "a\u{202E}b", "a\u{200B}b"];
    let too_long = "x".repeat(257);
    for bad in unseen.into_iter().chain(not_safe).chain([&*too_long]) {
        assert_eq!(Name::new(bad), Err(NotKept::Name), "{bad:?}");
    }
    let longest = "x".repeat(64);
    assert_eq!(Mark::new(&longest).unwrap().as_str(), longest);
    for bad in ["", "two words", "\u{e9}", "a\n", &"x".repeat(65)] {
        assert_eq!(Mark::new(bad), Err(NotKept::Mark), "{bad:?}");
    }
    assert_ne!(NotKept::Name.to_string(), NotKept::Mark.to_string());
}

/// Either goes into a log line when something is wrong with it.
#[test]
fn the_debug_form_of_an_act_and_of_its_entry_shows_no_body_and_no_name() {
    let act = Act {
        actor: Who::PersonAsNamed(Name::new("Ada Lovelace").unwrap()).into(),
        ..act(&stamps().1, json!("the words of a device"))
    };
    let shown = [format!("{act:?}"), format!("{:?}", Entry::of(act).unwrap())];
    for shown in shown {
        assert!(shown.contains("base.example.seen"), "{shown}");
        for hidden in ["Ada", "words"] {
            assert!(!shown.contains(hidden), "{shown}");
        }
    }
}

/// The store counts from 1, and up to the highest of its integers.
#[test]
fn a_stamp_has_a_number_that_a_store_can_have_counted_or_none() {
    let of = |start| {
        let boot = BootId::new("boot-1").unwrap();
        Stamps::new(stamps().0.clock(), untrusted(), boot, start)
    };
    assert_eq!(of(None).unwrap().now().at_utc_us(), 100_000_000);
    let highest = i64::MAX.unsigned_abs();
    for start in [0, highest + 1, u64::MAX] {
        assert_eq!(of(Some(start)).err(), Some(NotAStart), "{start}");
    }
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    for start in [Some(1), Some(highest), None] {
        let entry = Entry::of(act(&of(start).unwrap(), json!({}))).unwrap();
        writer.change(|change| append(change, &entry)).unwrap();
    }
    let starts = "SELECT ifnull(CAST(start AS TEXT), '-') FROM base_journal ORDER BY sequence";
    assert_eq!(ask(&folder, starts), ["1", &highest.to_string(), "-"]);
}

/// A time that is between two microseconds belongs to the earlier one, also before 1970, and one that no column holds
/// becomes the nearest.
#[test]
fn a_time_is_stored_in_whole_microseconds_since_1970() {
    let nanos = Duration::from_nanos;
    let far = Duration::from_secs(u64::try_from(i64::MAX).unwrap() / 1000);
    for (time, expected) in [
        (UNIX_EPOCH, 0),
        (UNIX_EPOCH + nanos(1_999), 1),
        (UNIX_EPOCH - nanos(1), -1),
        (UNIX_EPOCH - nanos(1_000), -1),
        (UNIX_EPOCH - nanos(1_001), -2),
        (UNIX_EPOCH + far, i64::MAX),
        (UNIX_EPOCH - far, i64::MIN),
    ] {
        assert_eq!(stamp::micros(time), expected, "{time:?}");
    }
}

/// Every file of a folder that is compiled into the node.
fn sources(folder: &Path) -> Vec<PathBuf> {
    if folder.is_file() {
        return vec![folder.to_owned()];
    }
    let inside = fs::read_dir(folder).unwrap().map(|it| it.unwrap().path());
    let inside = inside.filter(|path| path.file_stem().is_some_and(|name| name != "tests"));
    inside.flat_map(|path| sources(&path)).collect()
}

/// There is no way to shorten the journal, and no way to change what is in it. SQL has no case, and a statement may go
/// over several lines.
#[test]
fn no_statement_of_this_crate_deletes_or_changes_a_row() {
    // But for this one, of another table.
    let raises = "INSERT INTO BASE_WRITER (PART, GENERATION) VALUES (?, 1) \
        ON CONFLICT (PART) DO UPDATE SET GENERATION = GENERATION + 1 RETURNING GENERATION";
    // And for these two in one file, which refuses each table of this crate by its name.
    let follows = [
        "\"DELETE FROM {NAME} WHERE {ROW}\"",
        "\"UPDATE {NAME} SET {SETS} WHERE {ROW}\"",
    ];
    let sources = sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    assert!(sources.iter().any(|path| path.ends_with("src/journal.rs")));
    for path in sources {
        let text = fs::read_to_string(&path).unwrap().to_uppercase();
        let words = text.split(|ch: char| ch.is_whitespace() || ch == '\\');
        let text = words.filter(|word| !word.is_empty());
        let mut text = text.collect::<Vec<_>>().join(" ").replace(raises, "");
        if path.ends_with("src/store/follow.rs") {
            for statement in follows {
                text = text.replacen(statement, "", 1);
            }
        }
        for words in [
            "DELETE FROM",
            "UPDATE ",
            "REPLACE INTO",
            "DROP TABLE",
            "ALTER TABLE",
            "ON CONFLICT",
        ] {
            assert!(!text.contains(words), "{words} in {path:?}");
        }
    }
}
