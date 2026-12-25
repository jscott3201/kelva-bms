//! What a draft refuses: texts that hide something, rows that nobody declared, and too much of anything.

use proptest::prelude::*;

use super::*;
use crate::canonical::Reason;
use crate::record::FieldRefused;

/// Texts that no line has, whatever its length.
const HOSTILE: [&str; 12] = [
    "",
    " ",
    "\t",
    "two\nlines",
    "a\0b",
    "\u{1b}[2J",
    "a\u{7f}",
    "a\u{85}b",
    // They turn the direction of the text around, or show nothing.
    "abc\u{202e}fed",
    "\u{200b}",
    "\u{feff}",
    "\u{2028}",
];

/// The refusal of one change alone.
fn refusal(site: &mut Site, draft: DraftRef, change: RowChange<'_>) -> NotAChange {
    match unprepared(site.prepared(draft, &[change])) {
        DraftRefused::Change { at: 0, why } => why,
        other => panic!("{other:?}"),
    }
}

/// `n` bytes in characters of two bytes, and one of one byte when it is needed.
fn line(bytes: usize) -> String {
    let text = "ü".repeat(bytes / 2) + &"u".repeat(bytes % 2);
    assert_eq!(text.len(), bytes);
    text
}

/// The bytes of the canonical text of a row.
fn bytes_of(row: &Fields) -> usize {
    canonical::write_row(row, canonical::MAX_BYTES, canonical::DEPTH_OF_A_ROW)
        .unwrap()
        .len()
}

/// A row whose canonical text has this many bytes.
fn row_of(bytes: usize) -> Fields {
    let row = named(&"n".repeat(bytes - bytes_of(&named(""))));
    assert_eq!(bytes_of(&row), bytes);
    row
}

/// Fills a draft up without this crate, with so many changes, each with a key of 9 bytes and with a reason, a row before
/// and a row after of this many bytes.
pub(super) fn fill(
    site: &Site,
    draft: DraftRef,
    count: usize,
    [reason, before, after]: [usize; 3],
) {
    let id = draft.id;
    let text = |bytes| format!("CAST(zeroblob({bytes}) AS TEXT)");
    let [reason, before, after] = [reason, before, after].map(text);
    let does = format!(
        "WITH RECURSIVE number (n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM number WHERE n < {count}) \
         INSERT INTO model_draft_change \
             (draft, ordinal, at_utc_us, actor, source, reason, record, key, before, after) \
         SELECT '{id}', n, 0, '{{\"kind\":\"at_the_device\"}}', 'node', {reason}, 'point', \
             printf('in_%06d', n), {before}, {after} FROM number"
    );
    by_hand(&site.folder, &does);
}

#[test]
fn a_title_is_one_line_that_can_be_read_and_has_at_most_256_bytes() {
    let mut site = Site::new();
    let by = site.by();
    let longer = line(LONGEST_TEXT + 1);
    for title in HOSTILE.into_iter().chain([&*longer]) {
        let step = open(id(1), title, &by);
        assert_eq!(unprepared(step), DraftRefused::Title, "{title:?}");
    }
    let longest = line(LONGEST_TEXT);
    let step = open(id(1), &longest, &by).unwrap();
    site.store(&step).unwrap();
    assert_eq!(site.read(id(1)).unwrap().title, longest);
}

#[test]
fn a_key_and_a_reason_are_lines_that_can_be_read_and_have_a_bound() {
    let mut site = Site::new();
    let draft = site.open(1);
    let blower = named("Blower");
    let too_long = line(LONGEST_TEXT + 1);
    for key in HOSTILE.into_iter().chain([&*too_long]) {
        for after in [Some(&blower), None] {
            let why = refusal(&mut site, draft, point(key, after));
            assert_eq!(why, NotAChange::Key, "{key:?}");
        }
    }
    let too_long = line(LONGEST_REASON + 1);
    for reason in HOSTILE.into_iter().chain([&*too_long]) {
        for after in [Some(&blower), None] {
            let reason = Some(reason);
            let change = RowChange {
                reason,
                ..point("pt_1", after)
            };
            let why = refusal(&mut site, draft, change);
            assert_eq!(why, NotAChange::Reason, "{reason:?}");
        }
    }
    let (key, reason) = (line(LONGEST_TEXT), line(LONGEST_REASON));
    let change = RowChange {
        reason: Some(&reason),
        ..point(&key, Some(&blower))
    };
    site.add(draft, &[change]);
    let kept = site.changes(id(1)).remove(0);
    assert_eq!((kept.row.key, kept.reason), (key, Some(reason)));
}

#[test]
fn a_record_or_a_field_that_nobody_declared_or_that_is_operated_is_refused() {
    let mut site = Site::new();
    let draft = site.open(1);
    let blower = named("Blower");
    let long = "x".repeat(10_000);
    for (record, shown) in [
        ("fan", "fan"),
        ("", ""),
        ("Point", "Point"),
        ("point ", "point "),
        ("poi\u{202e}nt\n", "poi\\u{202e}nt\\n"),
        (&long, &long[..64]),
    ] {
        for after in [Some(&blower), None] {
            let change = RowChange {
                record,
                ..point("pt_1", after)
            };
            let why = refusal(&mut site, draft, change);
            assert_eq!(why, NotAChange::NoSuchRecord(shown.to_owned()));
        }
    }
    let record = "point";
    for (row, refused) in [
        (
            json!({ "name": "Fan", "held_value": 21.5 }),
            FieldRefused::Operated {
                record,
                field: "held_value",
            },
        ),
        (
            json!({ "name": "Fan", "na\nme": 1 }),
            FieldRefused::NotDeclared {
                record,
                field: "na\\nme".to_owned(),
            },
        ),
    ] {
        let row = fields(row);
        let why = refusal(&mut site, draft, point("pt_1", Some(&row)));
        assert_eq!(why, NotAChange::Field(refused));
    }
}

#[test]
fn a_row_that_no_revision_could_have_is_refused() {
    let mut site = Site::new();
    let draft = site.open(1);
    let nested = |lists| (0..lists).fold(json!(1), |value, _| json!([value]));
    let deepest = fields(json!({ "range": nested(DEEPEST_ROW - 1) }));
    let deeper = fields(json!({ "range": nested(DEEPEST_ROW) }));
    // Both are a `null` by the time that somebody has made JSON of them.
    let infinite = json!({ "range": [f64::INFINITY] });
    let no_number = json!({ "range": f64::NAN });
    let why = refusal(&mut site, draft, point("pt_1", Some(&deeper)));
    assert_eq!(why, NotAChange::TooDeep);
    for (row, reason) in [
        (fields(json!({ "name": null })), Reason::Null),
        (fields(infinite), Reason::Null),
        (fields(no_number), Reason::Null),
        (fields(json!({ "range": 1e300 })), Reason::NumberTooLarge),
        (
            fields(json!({ "stale_after_ms": 9_007_199_254_740_992_u64 })),
            Reason::NumberTooLarge,
        ),
    ] {
        let why = refusal(&mut site, draft, point("pt_1", Some(&row)));
        let form = canonical::Refused { reason, at: None };
        assert_eq!(why, NotAChange::Form(form), "{row:?}");
    }
    site.add(draft, &[point("pt_1", Some(&deepest))]);
    assert_eq!(site.changes(id(1))[0].after, Some(deepest.clone()));
    // A revision can have it.
    let document = json!({ "point": { "pt_1": deepest } });
    let section = SectionDocument::of(declared::RECORDS, Section::Drivers, &document);
    assert!(section.is_ok());
}

#[test]
fn a_row_has_at_most_64_kib() {
    let mut site = Site::new();
    let draft = site.open(1);
    let longer = row_of(LONGEST_ROW + 1);
    let why = refusal(&mut site, draft, point("pt_1", Some(&longer)));
    assert_eq!(why, NotAChange::TooLong);
    let longest = row_of(LONGEST_ROW);
    site.add(draft, &[point("pt_1", Some(&longest))]);
    assert_eq!(site.changes(id(1))[0].after, Some(longest));
}

/// What comes after the bound would be another refusal, and nobody has got there.
#[test]
fn a_row_that_is_too_long_is_not_written_to_its_end() {
    let mut site = Site::new();
    let draft = site.open(1);
    let texts = vec!["n".repeat(1_000); 66];
    for name in [
        json!("n".repeat(LONGEST_ROW)),
        // Many small ones, and the names of the members count as well.
        json!(vec![1; LONGEST_ROW / 2]),
        json!(texts),
        json!({ "n".repeat(LONGEST_ROW): 1 }),
    ] {
        let row = fields(json!({ "name": name, "unit": null }));
        let why = refusal(&mut site, draft, point("pt_1", Some(&row)));
        assert_eq!(why, NotAChange::TooLong);
    }
}

#[test]
fn a_call_has_at_most_a_thousand_changes() {
    let mut site = Site::new();
    let draft = site.open(1);
    let blower = named("Blower");
    let keys: Vec<_> = (0..=MOST_IN_A_CALL).map(|at| format!("in_{at}")).collect();
    let changes = keys.iter().map(|key| point(key, Some(&blower)));
    let changes: Vec<_> = changes.collect();
    let too_many = unprepared(site.prepared(draft, &changes));
    assert_eq!(too_many, DraftRefused::TooMuch(Bound::ChangesInACall));
    let draft = site.add(draft, &changes[1..]);

    // They come in pages of as many, in their order and each once.
    let draft = site.add(draft, &changes[..1]);
    assert_eq!(site.page(draft.id, 0).unwrap().len(), MOST_IN_A_CALL);
    assert_eq!(site.page(draft.id, 1_000).unwrap().len(), 1);
    let ordinals = site.changes(id(1)).into_iter().map(|change| change.ordinal);
    assert!(ordinals.eq(1..=1_001));
    for after in [1_001, u64::MAX] {
        assert_eq!(site.page(draft.id, after), Ok(vec![]));
    }
}

/// The key and the reason count, and the row as it was and as it is to be.
#[test]
fn a_call_has_at_most_256_kib() {
    let mut site = Site::new();
    let draft = site.open(1);
    let row = row_of(LONGEST_ROW);
    let mut changes = ["in_1", "in_2", "in_3"]
        .map(|key| point(key, Some(&row)))
        .to_vec();
    let reason = line(LONGEST_REASON);
    // Of this one there is a row already.
    let of_the_last = |bytes| {
        let used = 3 * (4 + LONGEST_ROW) + 4 + LONGEST_REASON + bytes_of(&named("Fan"));
        row_of(LARGEST_CALL - used + bytes)
    };
    let last = |after| RowChange {
        reason: Some(&reason),
        ..point("pt_1", Some(after))
    };
    let (exact, over) = (of_the_last(0), of_the_last(1));
    changes.push(last(&over));
    let too_much = unprepared(site.prepared(draft, &changes));
    assert_eq!(too_much, DraftRefused::TooMuch(Bound::BytesInACall));
    changes[3] = last(&exact);
    let draft = site.add(draft, &changes);

    // A page of the changes stops there as well, and goes on without a gap.
    let draft = site.add(draft, &[point("in_4", Some(&row))]);
    let reasons: Vec<_> = (0..200).map(|at| format!("re_{at}")).collect();
    let reasons = reasons.iter().map(|key| RowChange {
        reason: Some(&reason),
        ..point(key, Some(&exact))
    });
    site.add(draft, &reasons.take(3).collect::<Vec<_>>());
    assert_eq!(site.page(id(1), 0).unwrap().len(), 4);
    let ordinals = site.changes(id(1)).into_iter().map(|change| change.ordinal);
    assert!(ordinals.eq(1..=8));
}

#[test]
fn a_draft_has_at_most_sixty_thousand_changes_with_those_that_were_taken_back() {
    let mut site = Site::new();
    let draft = site.open(1);
    fill(&site, draft, MOST_IN_A_DRAFT - 1, [1, 0, 2]);
    let (blower, pump) = (named("Blower"), named("Another pump"));
    let changes = [point("pt_1", Some(&blower)), point("pt_2", Some(&pump))];
    let full = DraftRefused::TooMuch(Bound::ChangesInADraft);
    assert_eq!(unprepared(site.prepared(draft, &changes)), full);
    let draft = site.add(draft, &changes[..1]);
    assert_eq!(unprepared(site.prepared(draft, &changes[1..])), full);
    // To take one back makes no room, because its row stays.
    let draft = site.take_back(draft, MOST_IN_A_DRAFT as u64);
    assert_eq!(unprepared(site.prepared(draft, &changes[1..])), full);
    // It can still be given up.
    site.discard(draft);
}

/// Everything counts that counts in a call, also of a change that was taken back: its row stays.
#[test]
fn a_draft_has_at_most_sixteen_mebibytes() {
    let mut site = Site::new();
    let draft = site.open(1);
    let blower = named("Blower");
    // What the change of `pt_1` adds.
    let adds = 4 + bytes_of(&named("Fan")) + bytes_of(&blower);
    let rest = LARGEST_DRAFT - adds;
    let each = [100, 5_000, 60_000];
    let (count, large) = (257, 9 + each.iter().sum::<usize>());
    fill(&site, draft, count, each);
    let last = format!(
        "UPDATE model_draft_change SET before = CAST(zeroblob({}) AS TEXT) WHERE ordinal = 1",
        each[1] + rest - count * large
    );
    by_hand(&site.folder, &last);
    let over = named("Blowers");
    let full = DraftRefused::TooMuch(Bound::BytesInADraft);
    let more = site.prepared(draft, &[point("pt_1", Some(&over))]);
    assert_eq!(unprepared(more), full);
    let draft = site.add(draft, &[point("pt_1", Some(&blower))]);
    let more = site.prepared(draft, &[point("pt_1", None)]);
    assert_eq!(unprepared(more), full);
    let draft = site.take_back(draft, 2);
    let more = site.prepared(draft, &[point("pt_1", None)]);
    assert_eq!(unprepared(more), full);
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 64,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// Whatever somebody sends is kept as it is or refused, and never kept as something else.
    #[test]
    fn any_text_is_kept_as_it_is_or_refused(
        title in any::<String>(),
        key in any::<String>(),
        reason in any::<String>(),
        name in any::<String>(),
    ) {
        let mut site = Site::new();
        let by = site.by();
        if let Ok(step) = open(id(2), &title, &by) {
            site.store(&step).unwrap();
            prop_assert_eq!(site.read(id(2)).unwrap().title, title);
        } else {
            prop_assert!(!is_line(&title, LONGEST_TEXT));
        }
        let draft = site.open(1);
        let after = named(&name);
        let change = RowChange { reason: Some(&reason), ..point(&key, Some(&after)) };
        if let Ok(step) = site.prepared(draft, &[change]) {
            site.store(&step).unwrap();
            let kept = site.changes(id(1)).remove(0);
            prop_assert_eq!(kept.row.key, key);
            prop_assert_eq!(kept.reason, Some(reason));
            prop_assert_eq!(kept.after, Some(after));
        } else {
            prop_assert!(!is_line(&key, LONGEST_TEXT) || !is_line(&reason, LONGEST_REASON));
        }
    }

    /// The rows of a draft against a list that is kept by hand: of each row, what the last change that counts has
    /// made of it.
    #[test]
    fn what_a_draft_makes_of_a_row_is_what_its_changes_that_count_have_made_of_it(
        steps in prop::collection::vec((0..4_usize, 0..4_usize, any::<prop::sample::Index>()), 1..24),
    ) {
        const KEYS: [&str; 4] = ["pt_1", "pt_2", "pt_3", "pt_4"];
        let names = ["Fan", "Pump", "Valve"].map(named);
        let head = |key: usize| names.get(key).filter(|_| key < 2).cloned();
        let mut site = Site::new();
        let mut draft = site.open(1);
        // The key, the row after, and whether it counts.
        let mut made: Vec<(usize, Option<Fields>, bool)> = Vec::new();
        for (key, name, which) in steps {
            let last = |made: &[(usize, Option<Fields>, bool)]| {
                made.iter().rposition(|(of, _, counts)| *of == key && *counts)
            };
            if name == 3 && !made.is_empty() {
                // Takes a change back, if it is the last of its row.
                let at = which.index(made.len());
                let later = made.iter().skip(at + 1).any(|it| it.0 == made[at].0 && it.2);
                let step = site.taking_back(draft, at as u64 + 1);
                prop_assert_eq!(step.is_ok(), made[at].2 && !later);
                if let Ok(step) = step {
                    draft = site.store(&step).unwrap();
                    made[at].2 = false;
                }
                continue;
            }
            let before = last(&made).map_or_else(|| head(key), |at| made[at].1.clone());
            let after = names.get(name).cloned();
            let step = site.prepared(draft, &[point(KEYS[key], after.as_ref())]);
            prop_assert_eq!(step.is_ok(), before != after);
            if let Ok(step) = step {
                draft = site.store(&step).unwrap();
                made.push((key, after, true));
                let kept = site.changes(id(1)).pop().unwrap();
                prop_assert_eq!(kept.before, before);
            }
        }
        let kept = site.changes(id(1)).into_iter();
        let kept: Vec<_> = kept.map(|it| (it.row.key, it.after, it.taken_back.is_none())).collect();
        let made = made.into_iter().map(|(key, after, counts)| (KEYS[key].to_owned(), after, counts));
        prop_assert_eq!(kept, made.collect::<Vec<_>>());
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// A call that is not as large as it could be takes one read of the store and one change more than it needs.
    #[test]
    fn calls_bring_every_change_and_are_as_large_as_a_draft_takes_them(
        changes in prop::collection::vec(prop_oneof![0..300_usize, 1_000..LARGEST_CALL + 2], 0..60),
        small in 0..2_500_usize,
    ) {
        let bytes: Vec<_> = changes.into_iter().chain(std::iter::repeat_n(1, small)).collect();
        let calls = in_calls(bytes.iter().copied());
        prop_assert_eq!(calls.iter().sum::<usize>(), bytes.len());
        let mut rest = &bytes[..];
        for count in calls {
            let (call, more) = rest.split_at(count);
            let size: usize = call.iter().sum();
            prop_assert!((1..=MOST_IN_A_CALL).contains(&count));
            // One that no call can take is alone, and the draft refuses it.
            prop_assert!(size <= LARGEST_CALL || count == 1);
            let is_full = more.first().is_none_or(|next| size + next > LARGEST_CALL);
            prop_assert!(is_full || count == MOST_IN_A_CALL);
            rest = more;
        }
    }
}
