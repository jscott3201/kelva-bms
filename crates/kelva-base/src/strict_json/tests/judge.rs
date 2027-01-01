//! `serde_json` as the judge: the reader takes what it takes, and nothing else.

use std::cell::Cell;
use std::collections::HashSet;
use std::fmt;

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::{Index, select};
use proptest::test_runner::{Config, RngSeed, TestRunner};
use serde::de::{Deserialize, Deserializer, MapAccess, Visitor};
use serde_json::value::RawValue;

use super::*;

/// The entries of an object in the order of the text, those of a key that comes again too.
struct Entries<'t>(Vec<(String, &'t RawValue)>);

impl<'de> Deserialize<'de> for Entries<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Keep;
        impl<'de> Visitor<'de> for Keep {
            type Value = Entries<'de>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(Entries(entries))
            }
        }
        deserializer.deserialize_map(Keep)
    }
}

/// The [outline](super::outline) of a text as `serde_json` reads it, if it takes the text and that is one object.
fn judged(text: &[u8]) -> Option<String> {
    let whole: &RawValue = serde_json::from_slice(text).ok()?;
    whole.get().starts_with('{').then(|| inside(whole.get()))?
}

/// The outline of one value. A `RawValue` is not looked into for half of a surrogate pair, so each text is read again.
fn inside(value: &str) -> Option<String> {
    Some(match value.as_bytes().first()? {
        b'"' => format!("{:?}", serde_json::from_str::<String>(value).ok()?),
        b'[' => {
            let values: Vec<&RawValue> = serde_json::from_str(value).ok()?;
            let values: Option<Vec<_>> = values.iter().map(|it| inside(it.get())).collect();
            format!("[{}]", values?.join(", "))
        }
        b'{' => {
            let (mut keys, mut shown) = (HashSet::new(), Vec::new());
            for (key, value) in serde_json::from_str::<Entries<'_>>(value).ok()?.0 {
                let entry = format!("{key:?}: {}", inside(value.get())?);
                if keys.insert(key) {
                    shown.push(entry);
                }
            }
            format!("{{{}}}", shown.join(", "))
        }
        _ => value.to_owned(),
    })
}

const VALUES: [&str; 18] = [
    "null",
    "true",
    "false",
    "0",
    "-0",
    "47808",
    "-1.5",
    "2e0",
    "-3E+4",
    "1e999",
    "12345678901234567890",
    r#""""#,
    r#""a\"\\\/""#,
    r#""é\n""#,
    r#""\u00e9\ud83d\ude00""#,
    r#""// # [{,:""#,
    "\"\u{feff}\u{202e}\"",
    r#""\ud800""#,
];
const KEYS: [&str; 5] = [r#""a""#, r#""b""#, r#""\u0061""#, r#""""#, r#""é€""#];
/// What a change puts into a text.
const BYTES: &[u8] = b"{}[],:\"\\/#0189-.eE+ \n\r\ttfnuda\x00\x01\x0c\x7f\xc3\xa9\xff";

fn space() -> impl Strategy<Value = &'static str> + Clone {
    select(&["", " ", "\n", "\r\n\t"][..])
}

fn objects(value: impl Strategy<Value = String>) -> impl Strategy<Value = String> {
    let entry = (select(&KEYS[..]), space(), value);
    let entry = entry.prop_map(|(key, space, value)| format!("{key}{space}:{value}"));
    (vec(entry, 0..4), space()).prop_map(|(entries, space)| {
        let entries = entries.join(&format!("{space},"));
        format!("{space}{{{entries}{space}}}{space}")
    })
}

fn texts() -> impl Strategy<Value = String> {
    let plain = select(&VALUES[..]).prop_map(str::to_owned);
    let value = plain.prop_recursive(4, 24, 4, |inner| {
        let list = (vec(inner.clone(), 0..4), space());
        let list = list.prop_map(|(values, space)| format!("[{space}{}]", values.join(",")));
        prop_oneof![list, objects(inner)]
    });
    objects(value)
}

/// Each text as it was made and with one to three of its bytes changed.
#[test]
fn the_reader_takes_what_serde_json_takes_and_finds_the_same_in_it() {
    let bounds = Bounds {
        levels: 100,
        ..NODE_FILE
    };
    let (taken, refused) = (Cell::new(0), Cell::new(0));
    let agree = |text: &[u8]| {
        let ours = read(text, bounds).ok().map(Document::with_repeated_keys);
        let ours = ours.map(|(object, _)| outline_of(&object));
        let count = if ours.is_some() { &taken } else { &refused };
        count.set(count.get() + 1);
        prop_assert_eq!(ours, judged(text), "{}", text.escape_ascii());
        Ok(())
    };
    let change = (any::<Index>(), 0..3, select(BYTES));
    let mut runner = TestRunner::new(Config {
        cases: 6000,
        rng_seed: RngSeed::Fixed(4),
        failure_persistence: None,
        ..Config::default()
    });
    let run = runner.run(&(texts(), vec(change, 1..4)), |(text, changes)| {
        agree(text.as_bytes())?;
        let mut text = text.into_bytes();
        for (at, how, byte) in changes {
            let at = at.index(text.len() + 1);
            match (how, at < text.len()) {
                (0, true) => drop(text.remove(at)),
                (1, true) => text[at] = byte,
                _ => text.insert(at, byte),
            }
        }
        agree(&text)
    });
    run.unwrap();
    let (taken, refused) = (taken.get(), refused.get());
    println!("both took {taken} texts and refused {refused}");
    assert!(
        taken > 3000 && refused > 3000,
        "{taken} taken, {refused} refused"
    );
}
