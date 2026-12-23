//! What names the changes of a draft.

use kelva_base::digest::Digest;

use super::*;
use crate::revision::tests::by_hand;

fn digest_of(site: &mut Site) -> Digest {
    site.writer.read(|moment| digest(moment, id(1))).unwrap()
}

/// These are the bytes that are hashed. A change of them is another form of the digest, which every open plan and every
/// published draft has.
#[test]
fn the_digest_is_that_of_the_canonical_list_of_all_changes() {
    let mut site = Site::new();
    let draft = site.open(1);
    assert_eq!(digest_of(&mut site), Digest::of(b"[]"));
    let blower = named("Blower");
    let changes = [
        RowChange {
            reason: Some("wrong \"name\""),
            ..point("pt_1", Some(&blower))
        },
        point("pt_2", None),
    ];
    let draft = site.add(draft, &changes);
    site.clock.advance(Duration::from_secs(1));
    site.take_back(draft, 2);
    let who: kelva_base::id::PersonId = id(9);
    let actor = format!(
        r#""{{\"id\":\"{who}\",\"kind\":\"person\",\"known\":\"signed_in\",\"name\":\"{PERSON}\",\"session\":\"session-4\"}}""#
    );
    let one = format!(
        r#"{{"actor":{actor},"after":"{{\"name\":\"Blower\"}}","at_utc_us":1766400000000000,"before":"{{\"name\":\"Fan\"}}","key":"pt_1","ordinal":1,"read_in":1,"reason":"wrong \"name\"","record":"point","source":"workspace"}}"#
    );
    let two = format!(
        r#"{{"actor":{actor},"at_utc_us":1766400000000000,"before":"{{\"name\":\"Pump\"}}","key":"pt_2","ordinal":2,"read_in":1,"record":"point","source":"workspace","taken_back_by":{actor},"taken_back_utc_us":1766400001000000}}"#
    );
    assert_eq!(
        digest_of(&mut site),
        Digest::of(format!("[{one},{two}]").as_bytes())
    );
}

#[test]
fn each_part_of_a_change_is_in_the_digest() {
    let mut site = Site::new();
    let draft = site.open(1);
    let draft = site.add(
        draft,
        &[point("pt_1", Some(&named("Blower"))), point("pt_2", None)],
    );
    site.take_back(draft, 2);
    let mut seen = vec![digest_of(&mut site)];
    for sets in [
        "at_utc_us = 1",
        "actor = replace(actor, 'Ada', 'Bob')",
        "source = 'agent'",
        "reason = 'none'",
        "record = 'device'",
        "key = 'pt_9'",
        "read_in = 9",
        "before = '{}'",
        "after = '{\"name\":\"Heater\"}'",
        "taken_back_utc_us = 1",
        "taken_back_by = replace(taken_back_by, 'Ada', 'Bob')",
    ] {
        by_hand(
            &site.folder,
            &format!("UPDATE model_draft_change SET {sets} WHERE ordinal = 2"),
        );
        let digest = digest_of(&mut site);
        assert!(!seen.contains(&digest), "{sets}");
        seen.push(digest);
    }
}
