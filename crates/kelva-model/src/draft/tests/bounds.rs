//! What a draft refuses: texts that hide something, rows that nobody declared, and too much of anything.

use proptest::prelude::*;

use super::*;
use crate::canonical::{MAX_DEPTH, Reason};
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

/// A row whose canonical text has this many bytes.
fn row_of(bytes: usize) -> Fields {
    let empty = canonical::write_row(&named("")).unwrap().len();
    let row = named(&"n".repeat(bytes - empty));
    assert_eq!(canonical::write_row(&row).unwrap().len(), bytes);
    row
}

/// Fills a draft up without this crate. The rows have the numbers from 1 to `count`, and `after` as their new row.
fn fill(site: &mut Site, draft: DraftRef, count: usize, after: &str) {
    let id = draft.id;
    let does = format!(
        "WITH RECURSIVE number (n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM number WHERE n < {count}) \
         INSERT INTO model_draft_change (draft, ordinal, at_utc_us, actor, source, record, key, after) \
         SELECT '{id}', n, 0, '{{\"kind\":\"at_the_device\"}}', 'node', 'point', 'in_' || n, {after} FROM number"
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
    // The document, the rows of the record and the row are three objects already.
    let nested = |lists| (0..lists).fold(json!(1), |value, _| json!([value]));
    let deepest = fields(json!({ "range": nested(MAX_DEPTH - 3) }));
    let deeper = fields(json!({ "range": nested(MAX_DEPTH - 2) }));
    // Both are a `null` by the time that somebody has made JSON of them.
    let infinite = json!({ "range": [f64::INFINITY] });
    let no_number = json!({ "range": f64::NAN });
    for (row, reason) in [
        (deeper, Reason::TooDeep),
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
    let why = refusal(
        &mut site,
        draft,
        point("pt_1", Some(&row_of(LONGEST_ROW + 1))),
    );
    assert_eq!(why, NotAChange::TooLong);
    let longest = row_of(LONGEST_ROW);
    site.add(draft, &[point("pt_1", Some(&longest))]);
    assert_eq!(site.changes(id(1))[0].after, Some(longest));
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
    let first = site.writer.read(|moment| changes_after(moment, draft, 0));
    assert_eq!(first.unwrap(), MOST_IN_A_CALL);
    let second = site
        .writer
        .read(|moment| changes_after(moment, draft, 1_000));
    assert_eq!(second.unwrap(), 1);
    let ordinals = site.changes(id(1)).into_iter().map(|change| change.ordinal);
    assert!(ordinals.eq(1..=1_001));
    for after in [1_001, u64::MAX] {
        let none = site
            .writer
            .read(|moment| changes_after(moment, draft, after));
        assert_eq!(none.unwrap(), 0);
    }
}

/// How many changes the page after this one has.
fn changes_after(
    moment: &Transaction<'_>,
    draft: DraftRef,
    after: u64,
) -> Result<usize, DraftRefused> {
    super::super::changes(moment, draft.id, after).map(|page| page.len())
}

/// A row counts as it was and as it is to be.
#[test]
fn a_call_has_at_most_a_mebibyte_of_rows() {
    let mut site = Site::new();
    let draft = site.open(1);
    let row = row_of(LONGEST_ROW);
    let fan = canonical::write_row(&named("Fan")).unwrap().len();
    let keys: Vec<_> = (0..15).map(|at| format!("in_{at}")).collect();
    let mut changes: Vec<_> = keys.iter().map(|key| point(key, Some(&row))).collect();
    // One is there already, and what it was fills the rest up with what it is to be.
    let over = row_of(LONGEST_ROW - fan + 1);
    changes.push(point("pt_1", Some(&over)));
    let too_much = unprepared(site.prepared(draft, &changes));
    assert_eq!(too_much, DraftRefused::TooMuch(Bound::BytesInACall));
    let exact = row_of(LONGEST_ROW - fan);
    changes[15] = point("pt_1", Some(&exact));
    let mut draft = site.add(draft, &changes);

    // A page of the changes stops there as well, and goes on without a gap.
    for name in ["a", "b"] {
        let row = named(&name.repeat(LONGEST_ROW / 2));
        let changes: Vec<_> = keys.iter().map(|key| point(key, Some(&row))).collect();
        draft = site.add(draft, &changes[..10]);
    }
    let first = site.writer.read(|moment| changes_after(moment, draft, 0));
    assert_eq!(first.unwrap(), 16);
    let ordinals = site.changes(id(1)).into_iter().map(|change| change.ordinal);
    assert!(ordinals.eq(1..=36));
}

#[test]
fn a_draft_has_at_most_fifty_thousand_changes_with_those_that_were_taken_back() {
    let mut site = Site::new();
    let draft = site.open(1);
    fill(&mut site, draft, MOST_IN_A_DRAFT - 1, "'{}'");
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

#[test]
fn a_draft_has_at_most_sixteen_mebibytes_of_rows() {
    let mut site = Site::new();
    let draft = site.open(1);
    let blower = named("Blower");
    // What the change of `pt_1` adds.
    let adds = [named("Fan"), blower.clone()].map(|row| canonical::write_row(&row).unwrap().len());
    let rest = LARGEST_DRAFT - adds.iter().sum::<usize>();
    let (rows, large) = (256, rest / 256);
    fill(
        &mut site,
        draft,
        rows,
        &format!("CAST(zeroblob({large}) AS TEXT)"),
    );
    let last = format!(
        "UPDATE model_draft_change SET after = CAST(zeroblob({}) AS TEXT) WHERE ordinal = 1",
        large + rest % 256
    );
    by_hand(&site.folder, &last);
    let over = named("Blowers");
    let full = DraftRefused::TooMuch(Bound::BytesInADraft);
    let refused = site.prepared(draft, &[point("pt_1", Some(&over))]);
    assert_eq!(unprepared(refused), full);
    let draft = site.add(draft, &[point("pt_1", Some(&blower))]);
    let refused = site.prepared(draft, &[point("pt_1", None)]);
    assert_eq!(unprepared(refused), full);
}

/// What the bounds are, in the words of a refusal.
#[test]
fn a_refusal_says_how_much_there_may_be() {
    let says = [
        Bound::ChangesInACall,
        Bound::BytesInACall,
        Bound::ChangesInADraft,
        Bound::BytesInADraft,
    ]
    .map(|bound| DraftRefused::TooMuch(bound).to_string());
    let expected = [
        "there are at most 1000 changes in one call",
        "there are at most 1048576 bytes of rows in one call",
        "there are at most 50000 changes in one draft",
        "there are at most 16777216 bytes of rows in one draft",
    ];
    assert_eq!(says, expected);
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
