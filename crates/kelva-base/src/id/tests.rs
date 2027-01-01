#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::any::TypeId;
use std::collections::HashSet;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;

use super::*;

/// The last millisecond a ULID can hold.
const LAST_MILLIS: u64 = (1 << 48) - 1;

fn millis(since_epoch: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(since_epoch)
}

/// The text of an equipment id, for a test to damage.
fn equipment_text() -> String {
    EquipmentId::mint(millis(1_469_918_176_385), [0x5a; 10])
        .unwrap()
        .to_string()
}

/// `text` with the byte at `at` replaced.
fn with_byte(text: &str, at: usize, byte: char) -> String {
    let mut chars: Vec<char> = text.chars().collect();
    chars[at] = byte;
    chars.into_iter().collect()
}

/// The canonical form, written out apart from the parser.
fn is_canonical(text: &str) -> bool {
    let Some((prefix, ulid)) = text.split_once('_') else {
        return false;
    };
    EntityKind::ALL.iter().any(|kind| kind.prefix() == prefix)
        && ulid.len() == 26
        && ulid.starts_with(|first| ('0'..='7').contains(&first))
        && ulid.chars().all(|c| {
            c.is_ascii_digit() || (c.is_ascii_lowercase() && !matches!(c, 'i' | 'l' | 'o' | 'u'))
        })
}

fn any_kind() -> impl Strategy<Value = EntityKind> {
    select(EntityKind::ALL)
}

fn any_id() -> impl Strategy<Value = EntityId> {
    (any_kind(), 0..=LAST_MILLIS, any::<[u8; 10]>())
        .prop_map(|(kind, at, random)| EntityId::mint(kind, millis(at), random).unwrap())
}

// The register.

#[test]
fn no_two_kinds_share_a_prefix() {
    let mut seen = HashSet::new();
    for kind in EntityKind::ALL {
        assert!(
            seen.insert(kind.prefix()),
            "`{}` is claimed twice",
            kind.prefix()
        );
    }
}

#[test]
fn every_prefix_is_two_lower_case_letters() {
    for kind in EntityKind::ALL {
        let prefix = kind.prefix();
        assert_eq!(prefix.len(), PREFIX_LEN, "{prefix}");
        assert!(
            prefix.bytes().all(|byte| byte.is_ascii_lowercase()),
            "{prefix}"
        );
    }
}

/// Stored ids carry their prefix for good, so a row that changes or disappears orphans them. The
/// register table in `docs/design/configuration-identity.md` is the source of this list.
#[test]
fn each_agreed_prefix_keeps_its_kind() {
    use EntityKind::*;
    let agreed = [
        ("st", Site),
        ("bd", Building),
        ("sp", Space),
        ("eq", Equipment),
        ("gr", EquipmentGroup),
        ("pt", Point),
        ("pf", ProposedFact),
        ("nd", Node),
        ("nw", Network),
        ("dv", Device),
        ("pg", Program),
        ("bn", Binding),
        ("dp", Deployment),
        ("us", Person),
        ("ag", Agent),
        ("sv", Service),
        ("ap", Application),
        ("gt", Grant),
        ("tk", Token),
        ("se", Secret),
        ("dr", Draft),
        ("jn", Journal),
        ("sc", Schedule),
        ("ca", Calendar),
        ("cl", Claim),
        ("al", Alarm),
        ("ar", AlarmRule),
        ("ac", AlarmClass),
        ("fc", FaultCase),
        ("wi", WorkItem),
        ("pr", Proposal),
        ("de", DemandEvent),
    ];
    let register: Vec<_> = EntityKind::ALL
        .iter()
        .map(|kind| (kind.prefix(), *kind))
        .collect();
    assert_eq!(register, agreed);
    for (prefix, kind) in agreed {
        assert_eq!(EntityKind::from_prefix(prefix), Some(kind));
    }
}

#[test]
fn a_prefix_outside_the_register_names_no_kind() {
    for prefix in ["", "e", "zz", "EQ", "eq_", " eq", "equipment"] {
        assert_eq!(EntityKind::from_prefix(prefix), None, "{prefix:?}");
    }
}

// The text form.

/// The time part is the ULID specification's own example (`01ARYZ6S41`); the random parts spell
/// the whole alphabet in order.
#[test]
fn an_id_spells_its_time_and_randomness_in_crockford_base_32() {
    let at = millis(1_469_918_176_385);
    let cases = [
        (
            [0x00, 0x44, 0x32, 0x14, 0xc7, 0x42, 0x54, 0xb6, 0x35, 0xcf],
            "0123456789abcdef",
        ),
        (
            [0x84, 0x65, 0x3a, 0x56, 0xd7, 0xc6, 0x75, 0xbe, 0x77, 0xdf],
            "ghjkmnpqrstvwxyz",
        ),
    ];
    for (random, spelled) in cases {
        let id = PointId::mint(at, random).unwrap();
        assert_eq!(id.to_string(), format!("pt_01aryz6s41{spelled}"));
    }
}

#[test]
fn a_text_of_any_other_length_is_refused_by_length() {
    let id = equipment_text();
    let long = "eq_".repeat(1_000_000);
    for text in [
        "",
        "_",
        "eq",
        "eq_",
        &id[..28],
        &format!("{id}0"),
        &format!("{id}\n"),
        &long,
    ] {
        assert_eq!(
            text.parse::<EntityId>(),
            Err(ParseIdError::WrongLength { found: text.len() }),
            "{} bytes",
            text.len()
        );
    }
}

#[test]
fn an_unregistered_prefix_is_refused() {
    let ulid = &equipment_text()[3..];
    for prefix in ["zz", "EQ", "Eq", "00", "__", "  ", "\0\0", "é"] {
        let text = format!("{prefix}_{ulid}");
        assert_eq!(
            text.parse::<EntityId>(),
            Err(ParseIdError::UnknownPrefix),
            "{prefix:?}"
        );
    }
    // A character that starts inside the prefix and ends outside it.
    let text = format!("e\u{20ac}{}", &ulid[1..]);
    assert_eq!(text.len(), ID_LEN);
    assert_eq!(text.parse::<EntityId>(), Err(ParseIdError::UnknownPrefix));
}

#[test]
fn anything_but_an_underscore_after_the_prefix_is_refused() {
    for separator in ['-', '0', ' ', ':'] {
        assert_eq!(
            with_byte(&equipment_text(), 2, separator).parse::<EntityId>(),
            Err(ParseIdError::UnexpectedCharacter { at: 2 })
        );
    }
}

#[test]
fn upper_case_and_the_letters_outside_the_alphabet_are_refused_wherever_they_stand() {
    let id = equipment_text();
    for at in 3..ID_LEN {
        for byte in [
            'A', 'Z', 'i', 'l', 'o', 'u', 'I', 'L', 'O', 'U', '_', '-', ' ', '\0',
        ] {
            assert_eq!(
                with_byte(&id, at, byte).parse::<EntityId>(),
                Err(ParseIdError::UnexpectedCharacter { at }),
                "{byte:?} at {at}"
            );
        }
    }
}

#[test]
fn a_ulid_of_more_than_128_bits_is_refused() {
    let largest = format!("eq_7{}", "z".repeat(25));
    assert_eq!(largest.parse::<EntityId>().unwrap().to_string(), largest);
    for first in "89abcdefghjkmnpqrstvwxyz".chars() {
        assert_eq!(
            with_byte(&largest, 3, first).parse::<EntityId>(),
            Err(ParseIdError::UnexpectedCharacter { at: 3 }),
            "{first}"
        );
    }
}

// What has the form of an id.

/// The form, looked for at every place of the text instead of piece by piece.
fn first_by_hand(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let is_word = |ch: &char| matches!(ch, 'a'..='z' | '0'..='9' | '_');
    let has_the_form = |piece: &[char]| {
        piece[..2].iter().all(|ch| ch.is_ascii_lowercase())
            && piece[2] == '_'
            && piece[3..]
                .iter()
                .all(|ch| is_word(ch) && !matches!(ch, '_' | 'i' | 'l' | 'o' | 'u'))
    };
    let mut places = chars.windows(ID_LEN).enumerate();
    let found = places.find(|(at, piece)| {
        let is_alone = !chars[..*at].last().is_some_and(is_word)
            && !chars.get(at + ID_LEN).is_some_and(is_word);
        is_alone && has_the_form(piece)
    });
    found.map(|(_, piece)| piece.iter().collect())
}

#[test]
fn the_form_of_an_id_asks_neither_for_a_registered_prefix_nor_for_128_bits() {
    let id = equipment_text();
    for text in [
        id.clone(),
        format!("zz{}", &id[2..]),
        with_byte(&id, 3, '8'),
        with_byte(&id, 3, 'z'),
    ] {
        assert_eq!(first_by_form(&text), Some(&text[..]));
    }
}

#[test]
fn a_ulid_is_written_with_32_characters() {
    let all: Vec<u8> = (0..=u8::MAX)
        .filter(|byte| is_ulid_character(*byte))
        .collect();
    assert_eq!(all, b"0123456789abcdefghjkmnpqrstvwxyz");
}

// Kinds kept apart.

/// The module's `compile_fail` example passes on any compile error, so it cannot show this alone.
#[test]
fn a_site_id_and_a_node_id_are_different_types() {
    assert_ne!(TypeId::of::<SiteId>(), TypeId::of::<NodeId>());
}

#[test]
fn a_node_id_is_refused_where_a_site_id_is_expected() {
    let node = NodeId::mint(millis(1), [7; 10]).unwrap();
    let wrong = WrongKind {
        expected: EntityKind::Site,
        found: EntityKind::Node,
    };
    assert_eq!(
        node.to_string().parse::<SiteId>(),
        Err(ParseIdError::WrongKind(wrong))
    );
    assert_eq!(SiteId::try_from(EntityId::from(node)), Err(wrong));
    assert_eq!(
        wrong.to_string(),
        "expected an id of the kind site (`st_`), found node (`nd_`)"
    );
}

#[test]
fn ids_of_two_kinds_differ_even_with_one_ulid() {
    let site = SiteId::mint(millis(1), [7; 10]).unwrap();
    let node = NodeId::mint(millis(1), [7; 10]).unwrap();
    assert_ne!(EntityId::from(site), EntityId::from(node));
}

// Minting.

#[test]
fn a_clock_outside_the_range_of_a_ulid_mints_nothing() {
    let mint = |at| SiteId::mint(at, [0; 10]);
    assert!(mint(UNIX_EPOCH).is_ok());
    assert_eq!(
        mint(UNIX_EPOCH - Duration::from_nanos(1)),
        Err(TimeOutOfRange)
    );
    assert!(mint(millis(LAST_MILLIS)).is_ok());
    assert_eq!(mint(millis(LAST_MILLIS + 1)), Err(TimeOutOfRange));
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Covers every string, and strings close enough to an id to get past the first checks.
    #[test]
    fn a_text_parses_exactly_when_it_is_canonical(
        text in prop_oneof![
            any::<String>(),
            "[a-z]{2}_[0-9a-z]{26}",
            "(st|eq|pt|nd)[_-][0-9a-hjkmnp-tv-z]{25,27}",
            "(st|eq|pt|nd)_[0-7][0-9a-hjkmnp-tv-z]{25}",
        ]
    ) {
        match text.parse::<EntityId>() {
            Ok(id) => {
                prop_assert!(is_canonical(&text));
                prop_assert_eq!(id.to_string(), text);
            }
            Err(error) => {
                prop_assert!(!is_canonical(&text), "refused: {}", error);
                prop_assert_eq!(
                    matches!(error, ParseIdError::WrongLength { .. }),
                    text.len() != ID_LEN
                );
            }
        }
    }

    /// Most of these have an id, or something close to one, beside other text.
    #[test]
    fn the_first_id_in_a_text_is_the_first_piece_with_its_form(
        pieces in vec(
            prop_oneof![
                3 => "[a-z]{2}_[0-9a-hjkmnp-tv-z]{26}",
                1 => "[a-zA0-9]{2}[_0-][0-9a-zA_]{25,27}",
                1 => "[a-z0-9]{2}[_0-][0-9a-hjkmnp-tv-z]{26}",
                3 => "[/. A\u{e9}]",
                1 => "[a-z0-9_]{1,2}",
                1 => any::<String>(),
            ],
            0..8,
        )
    ) {
        let text = pieces.concat();
        prop_assert_eq!(first_by_form(&text).map(str::to_owned), first_by_hand(&text));
    }

    #[test]
    fn every_minted_id_parses_back_to_itself(id in any_id()) {
        let text = id.to_string();
        prop_assert!(is_canonical(&text), "{}", text);
        prop_assert_eq!(text.len(), ID_LEN);
        prop_assert_eq!(text.parse::<EntityId>(), Ok(id));
    }

    #[test]
    fn a_typed_id_and_its_untyped_form_have_one_text(
        at in 0..=LAST_MILLIS,
        random in any::<[u8; 10]>(),
    ) {
        let point = PointId::mint(millis(at), random).unwrap();
        let untyped = EntityId::mint(EntityKind::Point, millis(at), random).unwrap();
        prop_assert_eq!(EntityId::from(point), untyped);
        prop_assert_eq!(PointId::try_from(untyped), Ok(point));
        prop_assert_eq!(point.to_string(), untyped.to_string());
        prop_assert_eq!(point.to_string().parse::<PointId>(), Ok(point));
    }

    /// A database orders the texts and Rust orders the values; a listing must not depend on which.
    #[test]
    fn ids_order_as_their_texts_do(a in any_id(), b in any_id()) {
        prop_assert_eq!(a.cmp(&b), a.to_string().cmp(&b.to_string()));
    }

    #[test]
    fn a_later_millisecond_mints_a_later_id(
        at in 0..LAST_MILLIS,
        earlier in any::<[u8; 10]>(),
        later in any::<[u8; 10]>(),
    ) {
        let first = ClaimId::mint(millis(at), earlier).unwrap();
        let second = ClaimId::mint(millis(at + 1), later).unwrap();
        prop_assert!(first < second);
    }
}
