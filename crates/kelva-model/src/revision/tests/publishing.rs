//! What a publication makes, and when it is refused.

use std::sync::Barrier;
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::SimulatedClock;

use super::*;

/// The texts and the digests stand here as another program gives them: `printf '%s' '<the text>' | shasum -a 256`.
#[test]
fn the_digest_of_a_revision_is_that_of_the_list_of_its_section_digests() {
    let folder = Folder::new();
    let mut writer = writer(&folder);
    let digests = publish_on(&mut writer, None, &[point("Fan"), grant("read")]).unwrap();
    let nothing = "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a";
    let list = format!(
        "{{\"access\":\"c3273b5082d2d4661f5a2e63c29e34188b090d8f4d4b22431a01d3c89727be70\",\
         \"command\":\"{nothing}\",\"control\":\"{nothing}\",\
         \"drivers\":\"4f656d51f83d709d189d8da9cbd458c30bb53cadbf1cbeb1407283f9c71adbd9\",\
         \"model\":\"{nothing}\",\"services\":\"{nothing}\",\"settings\":\"{nothing}\"}}"
    );
    let stored: String = writer
        .read(|moment| {
            let sql = "SELECT sections FROM model_revision";
            Ok::<_, Unreadable>(moment.query_row(sql, [], |row| row.get(0))?)
        })
        .unwrap();
    assert_eq!(stored, list);
    let list = crate::canonical::read(&stored).unwrap();
    assert_eq!(crate::canonical::write(&list).as_deref(), Ok(&stored[..]));
    assert_eq!(
        digests.digest().to_string(),
        "b63085983cb86c15ac1448640acdb34f1e29fe9482ba6da8e73bfcf5d2794bbc"
    );
    assert_eq!(digests.revision(), 1);
    let revision = head_of(&mut writer).unwrap().unwrap();
    assert_eq!(revision.digests, digests);
    for section in Section::ALL {
        let document = revision.document(section);
        assert_eq!(document.section(), section);
        let cited = digests.cite(section);
        assert_eq!(
            (cited.revision, cited.section_digest),
            (1, document.digest())
        );
        assert!(stored.contains(&format!("\"{}\":\"{}\"", section.name(), document.digest())));
    }
    assert_eq!(texts(revision.document(Section::Settings)), []);
}

#[test]
fn a_revision_keeps_what_it_does_not_touch_and_the_older_ones_stay_as_they_were() {
    let (_folder, mut writer) = site();
    let [one, two, three] = [1, 2, 3].map(|number| read_of(&mut writer, number).unwrap());
    assert_eq!(head_of(&mut writer), Ok(Some(three.clone())));
    for (revision, name, right) in [
        (&one, "Fan", None),
        (&two, "Fan", Some("read")),
        (&three, "Supply fan", Some("read")),
    ] {
        assert_eq!(revision.document(Section::Drivers), &point(name));
        let access = right.map_or_else(|| SectionDocument::empty(Section::Access), grant);
        assert_eq!(revision.document(Section::Access), &access);
    }
    let cite = |revision: &Revision, section| revision.digests.cite(section).section_digest;
    assert_eq!(cite(&one, Section::Drivers), cite(&two, Section::Drivers));
    assert_ne!(cite(&two, Section::Drivers), cite(&three, Section::Drivers));
    assert_ne!(one.digests.digest(), two.digests.digest());
    // Two names of the point and one grant: each is there once, and nothing for the sections with nothing in them.
    let documents = writer.read(|moment| {
        let sql = "SELECT count(*) FROM model_section_part";
        Ok::<_, Unreadable>(moment.query_row(sql, [], |row| row.get::<_, i64>(0))?)
    });
    assert_eq!(documents, Ok(3));
}

/// Whoever hangs with an older revision in memory costs only what is other in it.
#[test]
fn a_section_that_two_revisions_have_is_in_memory_once_for_whoever_reads_one_beside_the_other() {
    let (_folder, mut writer) = site();
    let two = Arc::new(read_of(&mut writer, 2).unwrap());
    let these = [Arc::clone(&two)];
    let three = writer.read(|moment| read_beside(moment, 3, &these));
    let three = three.unwrap();
    assert_eq!(Ok(&three), read_of(&mut writer, 3).as_ref());
    let is_one = Section::ALL.map(|it| std::ptr::eq(two.document(it), three.document(it)));
    let is_other = Section::ALL.map(|it| it == Section::Drivers);
    assert_eq!(is_one, is_other.map(|it| !it));
}

#[test]
fn a_revision_says_who_published_it_when_and_what_checked_it() {
    let folder = Folder::new();
    let mut writer = writer(&folder);
    let checked_by = build();
    for (base, at) in [
        (
            None,
            UNIX_EPOCH + Duration::from_nanos(1_766_400_000_000_001_999),
        ),
        (Some(1), UNIX_EPOCH - Duration::from_nanos(1)),
    ] {
        let clock = SimulatedClock::starting_at(at).clock();
        let base = base_of(&mut writer, base).unwrap();
        let publication = Publication {
            base: &base,
            at_utc_us: micros(clock.now().civil()),
            publisher: &Personal::new("Jürgen \"J\" O'Neil".to_owned()),
            summary: "🔧 \\ two\u{200d}",
            checked_by: &checked_by,
            sections: &[],
        };
        let digests = writer
            .change(|change| publish(change, &publication))
            .unwrap();
        let revision = read_of(&mut writer, digests.revision()).unwrap();
        assert_eq!(revision.publisher, *publication.publisher);
        assert_eq!(revision.summary, publication.summary);
        assert_eq!(revision.checked_by, checked_by);
        // The microsecond that it was in.
        let after = at.duration_since(revision.published_at).unwrap();
        assert!(after < Duration::from_micros(1), "{after:?}");
    }
}

#[test]
fn the_head_is_the_last_one_published_also_when_the_clock_was_set_back() {
    let folder = Folder::new();
    let mut writer = writer(&folder);
    let clock = SimulatedClock::starting_at(UNIX_EPOCH + Duration::from_secs(1_766_400_000));
    let checked_by = build();
    for (base, right) in [(None, "publish"), (Some(1), "read")] {
        let base = base_of(&mut writer, base).unwrap();
        let publication = Publication {
            base: &base,
            at_utc_us: micros(clock.clock().now().civil()),
            publisher: &Personal::new("J. Meyer".to_owned()),
            summary: "A grant",
            checked_by: &checked_by,
            sections: &[grant(right)],
        };
        assert!(
            writer
                .change(|change| publish(change, &publication))
                .is_ok()
        );
        clock.set_civil(UNIX_EPOCH);
    }
    let head = head_of(&mut writer).unwrap().unwrap();
    assert_eq!(head.digests.revision(), 2);
    assert_eq!(head.document(Section::Access), &grant("read"));
}

/// With a service that keeps what it changes directly in a table of its own, as each of them does.
#[test]
fn an_edit_of_an_operated_field_moves_neither_the_head_nor_a_digest() {
    fn change_directly(
        service: &Connection,
        field: Result<crate::record::OperatedField, crate::record::FieldRefused>,
        value: &str,
    ) -> Result<(), crate::record::FieldRefused> {
        let sql = "INSERT INTO other_operated VALUES (?, ?)";
        service.execute(sql, [field?.name(), value]).unwrap();
        Ok(())
    }
    let (folder, mut writer) = site();
    let before = head_of(&mut writer).unwrap();
    let service = Connection::open(folder.file()).unwrap();
    let table = "CREATE TABLE other_operated (field TEXT NOT NULL, value TEXT NOT NULL) STRICT";
    service.execute_batch(table).unwrap();
    for value in ["number:20", "number:21.5"] {
        let held = declared::POINT.operated("held_value");
        assert_eq!(change_directly(&service, held, value), Ok(()));
        assert_eq!(head_of(&mut writer).unwrap(), before);
    }
    // A configured field does not get there, and an operated one gets into no revision.
    let name = declared::POINT.operated("name");
    assert!(change_directly(&service, name, "Exhaust fan").is_err());
    let edits = "SELECT count(*) FROM other_operated";
    let edits: i64 = service.query_row(edits, [], |row| row.get(0)).unwrap();
    assert_eq!(edits, 2);
    let row = json!({ "point": { "pt_1": { "name": "Supply fan", "held_value": "number:20" } } });
    assert!(SectionDocument::of(declared::RECORDS, Section::Drivers, &row).is_err());
    assert_eq!(head_of(&mut writer).unwrap(), before);
}

#[test]
fn a_publication_that_was_made_against_another_head_is_refused() {
    let folder = Folder::new();
    let mut writer = writer(&folder);
    assert_eq!(head_of(&mut writer), Ok(None));
    let moved = |base, head| refused(NotPublished::HeadMoved { base, head });
    let early = publish_on(&mut writer, Some(1), &[grant("read")]);
    assert_eq!(early, moved(Some(1), None));
    publish_on(&mut writer, None, &[]).unwrap();
    publish_on(&mut writer, Some(1), &[]).unwrap();
    let before = head_of(&mut writer).unwrap();
    for base in [None, Some(0), Some(1), Some(3), Some(u64::MAX)] {
        let late = publish_on(&mut writer, base, &[grant("read")]);
        assert_eq!(late, moved(base, Some(2)));
    }
    assert_eq!(head_of(&mut writer).unwrap(), before);
    assert_eq!(publish_on(&mut writer, Some(2), &[]).unwrap().revision(), 3);
}

#[test]
fn of_publications_at_once_one_is_published_and_no_number_is_missing() {
    let folder = Folder::new();
    let rounds = 12;
    let writers = [(); 4].map(|()| writer(&folder));
    let together = Barrier::new(writers.len());
    // Nothing in a thread may panic: the others would wait for it for ever.
    let answers: Vec<Vec<_>> = thread::scope(|scope| {
        let publishers: Vec<_> = writers
            .into_iter()
            .enumerate()
            .map(|(publisher, mut writer)| {
                let together = &together;
                let publish_each_round = move || {
                    let publish_in = |round: u64| {
                        let base = (round > 0).then_some(round);
                        let name = format!("Fan {publisher} of {round}");
                        // Each round begins when the one before has a head.
                        together.wait();
                        publish_on(&mut writer, base, &[point(&name)])
                    };
                    (0..rounds).map(publish_in).collect()
                };
                scope.spawn(publish_each_round)
            })
            .collect();
        let answers = publishers.into_iter().map(|it| it.join().unwrap());
        answers.collect()
    });
    let mut writer = writer(&folder);
    for round in 0..rounds {
        let of_round = answers.iter().map(|answers| &answers[round as usize]);
        let (published, late): (Vec<_>, Vec<_>) = of_round.partition(|answer| answer.is_ok());
        let [Ok(digests)] = published[..] else {
            panic!("{} were published in round {round}", published.len());
        };
        assert_eq!(digests.revision(), round + 1);
        let base = (round > 0).then_some(round);
        let head = Some(round + 1);
        for answer in late {
            assert_eq!(answer, &refused(NotPublished::HeadMoved { base, head }));
        }
        let revision = read_of(&mut writer, round + 1).unwrap();
        assert_eq!(&revision.digests, digests);
    }
    assert_eq!(
        head_of(&mut writer).unwrap().unwrap().digests.revision(),
        rounds
    );
}

/// As the journal entry of a publication will be.
#[test]
fn what_is_stored_with_a_revision_is_there_with_it_or_neither_is() {
    let (_folder, mut writer) = site();
    let checked_by = build();
    let base = base_of(&mut writer, Some(3)).unwrap();
    let publication = Publication {
        base: &base,
        at_utc_us: micros(Clock::system().now().civil()),
        publisher: &Personal::new("J. Meyer".to_owned()),
        summary: "A grant",
        checked_by: &checked_by,
        sections: &[grant("publish")],
    };
    let mut numbers = Vec::new();
    for fails in [true, false] {
        let changed = writer.change(|change| {
            let digests = publish(change, &publication)?;
            numbers.push(digests.revision());
            if fails {
                return Err(NotPublished::from(StoreError::Full));
            }
            Ok(digests)
        });
        assert_eq!(changed.is_err(), fails);
        let head = head_of(&mut writer).unwrap().unwrap();
        assert_eq!(head.digests.revision(), if fails { 3 } else { 4 });
    }
    // The number of the one that is not there was never given.
    assert_eq!(numbers, [4, 4]);
}

/// Publishes nothing but these words and pins on `base`.
fn publish_words(
    writer: &mut Writer,
    base: Option<u64>,
    [publisher, summary, node_version]: [&str; 3],
    pins: BTreeMap<String, String>,
) -> Result<Digests, ChangeError<NotPublished>> {
    let node_version = node_version.to_owned();
    let checked_by = Build { node_version, pins };
    let base = base_of(writer, base)?;
    let publication = Publication {
        base: &base,
        at_utc_us: micros(Clock::system().now().civil()),
        publisher: &Personal::new(publisher.to_owned()),
        summary,
        checked_by: &checked_by,
        sections: &[],
    };
    writer.change(|change| publish(change, &publication))
}

/// What is published can also be read: the bounds of the two are the same.
#[test]
fn a_publication_that_says_too_little_or_too_much_is_refused() {
    let (_folder, mut writer) = site();
    let before = head_of(&mut writer).unwrap();
    // Two bytes for each character.
    let longest = "ü".repeat(MAX_WORDS / 2);
    let longer = format!("{longest}y");
    for words in ["", "two\nlines", "\u{1b}[2J", "\u{85}", &longer] {
        for (at, what) in ["publisher", "summary", "node version"]
            .into_iter()
            .enumerate()
        {
            let mut all = [&longest[..]; 3];
            all[at] = words;
            let answer = publish_words(&mut writer, Some(3), all, BTreeMap::new());
            assert_eq!(answer, refused(NotPublished::NotOneLine(what)), "{words:?}");
        }
    }
    // With the `{"":""}` around it, and two bytes for each character but one.
    let pins = |bytes: usize| {
        let pin = "ü".repeat((bytes - 7) / 2) + &"x".repeat((bytes - 7) % 2);
        BTreeMap::from([(String::new(), pin)])
    };
    let answer = publish_words(&mut writer, Some(3), [&longest; 3], pins(MAX_PINS + 1));
    assert_eq!(answer, refused(NotPublished::TooManyPins));
    let twice = publish_on(&mut writer, Some(3), &[grant("read"), grant("publish")]);
    assert_eq!(twice, refused(NotPublished::SectionTwice(Section::Access)));
    assert_eq!(head_of(&mut writer).unwrap(), before);

    publish_words(&mut writer, Some(3), [&longest; 3], pins(MAX_PINS)).unwrap();
    let head = head_of(&mut writer).unwrap().unwrap();
    let publisher = head.publisher.reveal_personal();
    assert_eq!((publisher, &head.summary), (&longest, &longest));
    assert_eq!(head.checked_by.pins, pins(MAX_PINS));
}

#[test]
fn a_refusal_says_what_is_wrong() {
    let (base, head) = (None, Some(4));
    let (revision, part) = (3, Part::Last);
    let altered = Unreadable::Altered { revision, part };
    for (refusal, said) in [
        (
            NotPublished::HeadMoved { base, head },
            "the site revision none, and the head is 4",
        ),
        (
            NotPublished::NotOneLine("summary"),
            "the summary of a site revision is one line",
        ),
        (NotPublished::TooManyPins, "more than 4096 bytes"),
        (
            NotPublished::SectionTwice(Section::Access),
            "the section access is there twice",
        ),
        (
            NotPublished::OtherContent(Section::Model, PartName::WITHOUT_ID),
            "of the part _ of the section model: it was altered",
        ),
        (
            altered.into(),
            "the site revision 3 is not as it was published",
        ),
        (
            Unreadable::NeverPublished(5).into(),
            "there is no site revision 5",
        ),
    ] {
        let text = refusal.to_string();
        assert!(text.contains(said) && !text.contains('\n'), "{text}");
    }
}

#[test]
fn two_sections_that_change_places_give_another_digest() {
    let with = |one, other| {
        let folder = Folder::new();
        let mut writer = writer(&folder);
        let sections = [(one, "1"), (other, "2")];
        let sections = sections.map(|(section, text)| {
            // No record is in two sections, so this content is of none.
            of_text(section, &format!("{{\"a\":{text}}}"))
        });
        publish_on(&mut writer, None, &sections).unwrap().digest()
    };
    let (model, drivers) = (Section::Model, Section::Drivers);
    assert_ne!(with(model, drivers), with(drivers, model));
    assert_eq!(with(model, drivers), with(model, drivers));
}

#[test]
fn a_revision_that_nobody_published_is_not_there() {
    let (_folder, mut writer) = site();
    for number in [0, 4, u64::MAX] {
        let missing = read_of(&mut writer, number);
        assert_eq!(missing, Err(Unreadable::NeverPublished(number)));
    }
    let folder = Folder::new();
    let missing = read_of(&mut super::writer(&folder), 1);
    assert_eq!(missing, Err(Unreadable::NeverPublished(1)));
}

/// Publishes nothing new on this base.
fn publish_nothing_on(
    writer: &mut Writer,
    base: &Base,
) -> Result<Digests, ChangeError<NotPublished>> {
    let publication = Publication {
        base,
        at_utc_us: micros(Clock::system().now().civil()),
        publisher: &Personal::new("J. Meyer".to_owned()),
        summary: "Nothing",
        checked_by: &build(),
        sections: &[],
    };
    writer.change(|change| publish(change, &publication))
}

/// The store was restored after the head was read, and somebody has published something else since.
#[test]
fn a_head_with_the_number_of_the_base_and_another_digest_is_another_head() {
    let [(_folder, mut one), (_other, mut two)] = ["Fan", "Pump"].map(|name| {
        let folder = Folder::new();
        let mut writer = writer(&folder);
        publish_on(&mut writer, None, &[point(name)]).unwrap();
        (folder, writer)
    });
    let base = one.read(Base::read).unwrap();
    let (base_is, head) = (Some(1), Some(1));
    let moved = NotPublished::HeadMoved {
        base: base_is,
        head,
    };
    assert_eq!(publish_nothing_on(&mut two, &base), refused(moved));
    assert!(publish_nothing_on(&mut one, &base).is_ok());
}

/// Whoever is told of a revision can read all of it.
#[test]
fn a_section_that_is_gone_since_the_head_was_read_refuses_the_publication() {
    let (folder, mut writer) = site();
    let base = writer.read(Base::read).unwrap();
    by_hand(
        &folder,
        "DELETE FROM model_section_part WHERE document LIKE '%Supply fan%'",
    );
    let part = Part::OfSection(Section::Drivers, PartName::WITHOUT_ID);
    let revision = 3;
    let gone = Unreadable::Altered { revision, part };
    assert_eq!(publish_nothing_on(&mut writer, &base), refused(gone.into()));
}
