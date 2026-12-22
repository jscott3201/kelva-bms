//! A kill, a full disk, and a change of which nobody knows.

use super::*;

/// A document that does not fit into what SQLite keeps in memory, so that a part of it is in the log before the
/// change is stored.
fn large() -> SectionDocument {
    let rows = (0..12_000).map(|number| {
        let name = format!("{number:0>200}");
        (format!("pt_{number}"), json!({ "name": name }))
    });
    content(
        Section::Drivers,
        &json!({ "point": Value::Object(rows.collect()) }),
    )
}

/// SQLite adds to the log and changes nothing before its end, so a kill leaves the beginning of what was added.
#[test]
fn a_kill_leaves_the_old_head_or_the_new_one_and_it_is_whole() {
    for (what, document) in [("small", point("Exhaust fan")), ("large", large())] {
        let (folder, mut writer) = site();
        let old = head_of(&mut writer).unwrap();
        let before = folder.length_of_log();
        let checked_by = build();
        let publication = Publication {
            base: Some(3),
            at: Clock::system().now(),
            publisher: "J. Meyer",
            summary: "Another fan",
            checked_by: &checked_by,
            sections: &[document],
        };
        let mut killed = Vec::new();
        let stored = writer.change(|change| {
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
            // The next start goes on from there.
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
    let publication = Publication {
        base: Some(3),
        at: Clock::system().now(),
        publisher: "J. Meyer",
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

/// The same answer, and once the revision is there and once it is not. The same publication finds out.
#[test]
fn a_publication_of_which_nobody_knows_can_be_tried_again() {
    for is_there in [true, false] {
        let (folder, mut writer) = site();
        let before = folder.length_of_log();
        let away = folder.0.join("away");
        let checked_by = build();
        let publication = Publication {
            base: Some(3),
            at: Clock::system().now(),
            publisher: "J. Meyer",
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
        let again = writer.change(|change| publish(change, &publication));
        if is_there {
            let (base, head) = (Some(3), Some(4));
            assert_eq!(again, refused(NotPublished::HeadMoved { base, head }));
        } else {
            assert_eq!(again.unwrap().revision(), 4);
        }
        let head = head_of(&mut writer).unwrap().unwrap();
        assert_eq!(head.digests.revision(), 4);
        assert_eq!(head.document(Section::Access), &grant("publish"));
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
