//! A kill, a full disk, and a change of which nobody knows.

use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::SimulatedClock;

use super::*;

/// A hundred parts that do not fit into what SQLite keeps in memory, so that some of them are in the log before the change
/// is stored.
fn large() -> SectionDocument {
    let rows = (0..12_000).map(|number| {
        let name = format!("{number:0>200}");
        (format!("pt_{number:0>26}"), json!({ "name": name }))
    });
    content(
        Section::Drivers,
        &json!({ "point": Value::Object(rows.collect()) }),
    )
}

/// SQLite only adds to the log here, because it stays below the thousand pages at which SQLite writes it back into
/// the file and begins it again. So what a kill leaves is the log as it was and a beginning of what was added.
#[test]
fn a_kill_leaves_the_old_head_or_the_new_one_and_it_is_whole() {
    for (what, document) in [("small", point("Exhaust fan")), ("large", large())] {
        let (folder, mut writer) = site();
        let old = head_of(&mut writer).unwrap();
        let before = folder.length_of_log();
        let checked_by = build();
        let base = base_of(&mut writer, Some(3)).unwrap();
        let publication = Publication {
            base: &base,
            at_utc_us: micros(Clock::system().now().civil()),
            publisher: &Personal::new("J. Meyer".to_owned()),
            summary: "Another fan",
            checked_by: &checked_by,
            sections: &[document],
        };
        let mut killed = Vec::new();
        let stored = writer.change(|change| {
            // The head has been read, and nothing is written.
            assert!(Base::read(change)? == base);
            killed.push(folder.as_after_a_kill(folder.length_of_log()));
            let digests = publish(change, &publication)?;
            // Everything is done and nothing is stored.
            killed.push(folder.as_after_a_kill(folder.length_of_log()));
            Ok::<_, NotPublished>(digests)
        });
        assert_eq!(folder.length_of_log() > 1_000_000, what == "large");
        let new = head_of(&mut writer).unwrap();
        assert_eq!(new.as_ref().map(|new| &new.digests), stored.ok().as_ref());
        let after = folder.length_of_log();
        let cuts = 24;
        for cut in 0..cuts {
            // The very end is the last of them.
            killed.push(folder.as_after_a_kill(before + (after - before) * (cut + 1) / cuts));
        }
        for (at, left) in killed.iter().enumerate() {
            let mut writer = super::writer(left);
            let head = head_of(&mut writer).unwrap();
            let is_new = at == killed.len() - 1;
            assert!(
                head == if is_new { new.clone() } else { old.clone() },
                "{what}: {at}"
            );
            // The next start goes on from there. It would not, if the store had a part that the killed one was about to name.
            let base = if is_new { 4 } else { 3 };
            let next = publish_on(&mut writer, Some(base), &[grant("publish")]);
            assert_eq!(next.unwrap().revision(), base + 1);
        }
    }
}

#[test]
fn a_disk_without_room_leaves_the_head_as_it_was() {
    let (folder, mut writer) = site();
    let before = head_of(&mut writer).unwrap();
    let document = large();
    let checked_by = build();
    let base = base_of(&mut writer, Some(3)).unwrap();
    let publication = Publication {
        base: &base,
        at_utc_us: micros(Clock::system().now().civil()),
        publisher: &Personal::new("J. Meyer".to_owned()),
        summary: "Many points",
        checked_by: &checked_by,
        sections: &[document],
    };
    let limit = |change: &Transaction<'_>, pages: i64| {
        let set = change.pragma_update_and_check(None, "max_page_count", pages, |_| Ok(()));
        set.map_err(NotPublished::from)
    };
    let full = writer.change(|change| {
        let pages: i64 = change.pragma_query_value(None, "page_count", |row| row.get(0))?;
        limit(change, pages)?;
        publish(change, &publication)
    });
    assert_eq!(full, refused(StoreError::Full.into()));
    assert_eq!(head_of(&mut writer).unwrap(), before);
    // There is room again.
    drop(writer);
    let mut writer = super::writer(&folder);
    let digests = writer.change(|change| publish(change, &publication));
    assert_eq!(digests.unwrap().revision(), 4);
}

/// Whether `revision` is what `publication` made, as the documentation of [`publish`] says to find out.
fn is_of(revision: &Revision, publication: &Publication<'_>) -> bool {
    let mut sections = publication.sections.iter();
    let same = |it: &SectionDocument| revision.document(it.section()).digest() == it.digest();
    revision.publisher == *publication.publisher
        && revision.summary == publication.summary
        && Some(revision.published_at) == time_from_micros(publication.at_utc_us)
        && sections.all(same)
}

/// It is there, or it is not, or it is not and somebody has published the same a little later. The first and the
/// last give the same answer to a second try, and the revision tells them apart.
#[test]
fn a_publication_of_which_nobody_knows_is_found_out_by_its_revision() {
    for (is_there, another) in [(true, false), (false, false), (false, true)] {
        let (folder, mut writer) = site();
        let before = folder.length_of_log();
        let away = folder.0.join("away");
        let checked_by = build();
        let clock = SimulatedClock::starting_at(UNIX_EPOCH + Duration::from_secs(1_766_400_000));
        let base = base_of(&mut writer, Some(3)).unwrap();
        let publication = Publication {
            base: &base,
            at_utc_us: micros(clock.clock().now().civil()),
            publisher: &Personal::new("J. Meyer".to_owned()),
            summary: "A grant",
            checked_by: &checked_by,
            sections: &[grant("publish")],
        };
        let changed = writer.change(|change| {
            let digests = publish(change, &publication)?;
            fs::rename(folder.log(), &away).map_err(StoreError::from)?;
            Ok::<_, NotPublished>(digests)
        });
        assert_eq!(changed, Err(ChangeError::NotKnown(StoreError::Gone)));
        fs::rename(away, folder.log()).unwrap();
        // The log with the change in it, or as it was before.
        let log = if is_there {
            folder.length_of_log()
        } else {
            before
        };
        let left = folder.as_after_a_kill(log);
        let mut writer = super::writer(&left);
        if another {
            clock.advance(Duration::from_micros(1));
            let at_utc_us = micros(clock.clock().now().civil());
            let theirs = Publication {
                at_utc_us,
                ..publication
            };
            assert!(writer.change(|change| publish(change, &theirs)).is_ok());
        }
        let again = writer.change(|change| publish(change, &publication));
        if is_there || another {
            let (base, head) = (Some(3), Some(4));
            assert_eq!(again, refused(NotPublished::HeadMoved { base, head }));
        } else {
            assert_eq!(again.unwrap().revision(), 4);
        }
        let revision = read_of(&mut writer, 4).unwrap();
        assert_eq!(is_of(&revision, &publication), !another);
        assert_eq!(head_of(&mut writer), Ok(Some(revision)));
    }
}

#[test]
fn a_node_that_starts_again_finds_every_revision() {
    let (folder, mut writer) = site();
    let all = [1, 2, 3].map(|number| read_of(&mut writer, number));
    drop(writer);
    for _ in 0..2 {
        let mut writer = super::writer(&folder);
        assert_eq!([1, 2, 3].map(|number| read_of(&mut writer, number)), all);
        assert_eq!(head_of(&mut writer).map(Option::unwrap), all[2]);
    }
}
