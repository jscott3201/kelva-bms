//! Which values have which type.

use kelva_base::id::kind;
use serde_json::json;

use super::*;
use crate::draft::tests::text_id;

#[test]
fn a_value_has_the_type_of_its_field_or_it_is_a_problem() {
    let (person, site, point) = (
        text_id::<kind::Person>(1),
        text_id::<kind::Site>(1),
        text_id::<kind::Point>(1),
    );
    let people = ValueType::Id(&[EntityKind::Person, EntityKind::Agent]);
    let (wrong, kind) = (Err(Problem::WrongType), Err(Problem::WrongKind));
    let not_known = Err(Problem::ScopeNotKnown);
    let long = "a".repeat(LONGEST_WORD + 1);
    let longest = LARGEST_NUMBER as u64;
    for (value_type, value, expected) in [
        (
            people,
            json!(person),
            Ok(Says::Id(EntityKind::Person, &person)),
        ),
        (people, json!(point), kind),
        (people, json!(person[1..]), wrong),
        (people, json!(format!("{person} ")), wrong),
        (people, json!([person]), wrong),
        (
            ValueType::KeyOf("role"),
            json!("any\nkey"),
            Ok(Says::Key("role", "any\nkey")),
        ),
        (ValueType::KeyOf("role"), json!(1), wrong),
        (ValueType::Word, json!("read_2"), Ok(Says::AWord)),
        (ValueType::Word, json!(long[1..]), Ok(Says::AWord)),
        (ValueType::Word, json!(long), wrong),
        (ValueType::Word, json!(""), wrong),
        (ValueType::Word, json!("Read"), wrong),
        (ValueType::Word, json!("readAll"), wrong),
        (ValueType::Word, json!("2read"), wrong),
        (ValueType::Word, json!("read\n"), wrong),
        (ValueType::Words, json!([]), Ok(Says::AWord)),
        (ValueType::Words, json!(["read", "write"]), Ok(Says::AWord)),
        (ValueType::Words, json!(["read", "read"]), wrong),
        (ValueType::Words, json!(["read", 1]), wrong),
        (ValueType::Words, json!("read"), wrong),
        (ValueType::Text, json!("Zuluft «A»"), Ok(Says::ItIsRight)),
        (ValueType::Text, json!("a\u{202e}b"), wrong),
        (ValueType::Text, json!("t".repeat(LONGEST_TEXT + 1)), wrong),
        (ValueType::Whole, json!(0), Ok(Says::ItIsRight)),
        (ValueType::Whole, json!(5.0), Ok(Says::ItIsRight)),
        (ValueType::Whole, json!(longest), Ok(Says::ItIsRight)),
        (ValueType::Whole, json!(longest + 1), wrong),
        (ValueType::Whole, json!(-1), wrong),
        (ValueType::Whole, json!(1.5), wrong),
        (ValueType::Whole, json!("1"), wrong),
        (ValueType::Number, json!(-40), Ok(Says::ItIsRight)),
        (ValueType::Number, json!(85.5), Ok(Says::ItIsRight)),
        (ValueType::Number, json!(longest), Ok(Says::ItIsRight)),
        (
            ValueType::Number,
            json!(-LARGEST_NUMBER),
            Ok(Says::ItIsRight),
        ),
        (ValueType::Number, json!(longest + 1), wrong),
        (ValueType::Number, json!(-3.4e38), wrong),
        (ValueType::Number, json!("1"), wrong),
        (ValueType::Ipv4, json!("192.0.2.255"), Ok(Says::ItIsRight)),
        (ValueType::Ipv4, json!("192.0.2.055"), wrong),
        (ValueType::Ipv4, json!("192.0.2.0/24"), wrong),
        (ValueType::Ipv4, json!("192.0.2.20:47808"), wrong),
        (ValueType::Ipv4, json!("::1"), wrong),
        (
            ValueType::Ipv4WithPort,
            json!("192.0.2.20:47808"),
            Ok(Says::ItIsRight),
        ),
        // The same station for whoever reads it, and another text.
        (ValueType::Ipv4WithPort, json!("192.0.2.20:047808"), wrong),
        (ValueType::Ipv4WithPort, json!("192.0.2.20"), wrong),
        (ValueType::Ipv4WithPort, json!("[::1]:47808"), wrong),
        (ValueType::Ipv4WithPort, json!(47_808), wrong),
        (ValueType::RegisterName, json!("DEG_C"), Ok(Says::AWord)),
        (
            ValueType::RegisterName,
            json!("multi-state-value2"),
            Ok(Says::AWord),
        ),
        (ValueType::RegisterName, json!(long[1..]), Ok(Says::AWord)),
        (ValueType::RegisterName, json!(long), wrong),
        (ValueType::RegisterName, json!(""), wrong),
        (ValueType::RegisterName, json!("2-pipe"), wrong),
        (ValueType::RegisterName, json!("deg C"), wrong),
        (ValueType::RegisterName, json!("°C"), wrong),
        (
            ValueType::Scope,
            json!(site),
            Ok(Says::Id(EntityKind::Site, &site)),
        ),
        (ValueType::Scope, json!(point), kind),
        // It begins as an id does, and is a broken one.
        (ValueType::Scope, json!(site[..9]), wrong),
        (ValueType::Scope, json!("Air_Handling_Unit"), not_known),
        (
            ValueType::Scope,
            json!({ "class": "Air_Handling_Unit", "role": "setpoint" }),
            not_known,
        ),
        (ValueType::Scope, json!("a\nb"), wrong),
        (ValueType::Scope, json!(true), wrong),
        (ValueType::Text, json!(null), wrong),
    ] {
        assert_eq!(value_type.of(&value), expected, "{value_type:?}: {value}");
    }
}

#[test]
fn a_row_is_found_by_what_its_record_says() {
    let point = text_id::<kind::Point>(1);
    let (own, of) = (
        KeyType::Own(EntityKind::Point),
        KeyType::Of(EntityKind::Point),
    );
    let id = Says::Id(EntityKind::Point, &point);
    let grant = text_id::<kind::Grant>(1);
    let (longest, too_long) = ("n".repeat(LONGEST_TEXT), "n".repeat(LONGEST_TEXT + 1));
    for (key_type, key, expected) in [
        (own, &*point, Ok(Says::ItIsRight)),
        (of, &point, Ok(id)),
        (own, &grant, Err(Problem::WrongKind)),
        (of, &grant, Err(Problem::WrongKind)),
        (of, "", Err(Problem::WrongType)),
        (KeyType::Name, "Operator 2", Ok(Says::ItIsRight)),
        (KeyType::Name, "", Err(Problem::WrongType)),
        (KeyType::Name, "Operator\n2", Err(Problem::WrongType)),
        (KeyType::Name, "Oper\u{202e}ator", Err(Problem::WrongType)),
        (KeyType::Name, &longest, Ok(Says::ItIsRight)),
        (KeyType::Name, &too_long, Err(Problem::WrongType)),
    ] {
        assert_eq!(key_type.of(key), expected, "{key_type:?}: {key}");
    }
}

/// Not what a person writes in their own script: that is what they have to recognise.
#[test]
fn only_what_nobody_can_see_or_what_ends_a_quotation_is_spelled_out() {
    for (text, shown) in [
        ("AHU 1 «Zuluft» Tür", "AHU 1 «Zuluft» Tür"),
        ("e\u{301} नि", "e\u{301} नि"),
        ("a\"b\\c", r#"a\"b\\c"#),
        ("a\tb\r\n", r"a\tb\r\n"),
        ("a\u{0}b\u{7}", r"a\u{0}b\u{7}"),
        ("a\u{ad}\u{200c}\u{200d}b", r"a\u{ad}\u{200c}\u{200d}b"),
        (
            "\u{115f}\u{3164}\u{2800}\u{a0}",
            r"\u{115f}\u{3164}\u{2800}\u{a0}",
        ),
        ("\u{202e}\u{2066}\u{feff}", r"\u{202e}\u{2066}\u{feff}"),
    ] {
        assert_eq!(visible(text), shown);
    }
    assert_eq!(name("level_ceiling"), "level_ceiling");
    assert_eq!(name("Level ceiling"), "\"Level ceiling\"");
}

#[test]
fn only_a_name_that_is_longer_than_any_can_be_is_cut() {
    let longest = "n".repeat(LONGEST_TEXT);
    assert_eq!(cut(&longest), longest);
    let once = cut(&format!("{longest}n"));
    assert_eq!(once, format!("{longest}... ({} bytes)", LONGEST_TEXT + 1));
    assert_eq!(cut(&once), once);
    // As long as one that was cut can be, and longer.
    let ends = format!("{longest}... (18446744073709551615 bytes)");
    assert_eq!(cut(&ends), ends);
    let longer = format!("n{ends}");
    assert_eq!(
        cut(&longer),
        format!("{longest}... ({} bytes)", longer.len())
    );
}
