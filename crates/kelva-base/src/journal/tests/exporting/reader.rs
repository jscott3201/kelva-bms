//! Reads an export as somebody outside of the node does, who has the file, the note and nothing else. It uses no code of
//! the journal, so that a mistake there is not made twice.

use serde_json::Value as Json;
use sha2::{Digest as _, Sha256};

/// The names in the order in which the hash covers them, from the note, "What the hash covers".
const COVERED: &str = "sequence previous_hash at_utc_us recorded_late clock_trusted start boot boot_ns source_utc_us \
    kind operation actor_kind actor actor_name actor_sponsor actor_session actor_origin actor_known subject \
    subject_kind outcome reason body";

const NUMBERS: &str = "sequence at_utc_us recorded_late clock_trusted start boot_ns source_utc_us";

/// An entry of an export: each value as its text, by its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Read(Vec<(String, Option<String>)>);

impl Read {
    pub(super) fn get(&self, name: &str) -> Option<&str> {
        let found = self.0.iter().find(|(it, _)| it == name);
        found.unwrap_or_else(|| panic!("no {name}")).1.as_deref()
    }

    /// The hash, worked out from everything before it.
    pub(super) fn hash(&self) -> String {
        let mut bytes = Vec::new();
        for name in COVERED.split_whitespace() {
            let value = self.get(name).map(|text| {
                if NUMBERS.split_whitespace().any(|it| it == name) {
                    text.parse::<i64>().unwrap().to_be_bytes().to_vec()
                } else if name == "previous_hash" {
                    of_hex(text)
                } else {
                    text.as_bytes().to_vec()
                }
            });
            push(&mut bytes, value.as_deref());
        }
        let side: Json = serde_json::from_str(self.get("side_subjects").unwrap()).unwrap();
        let side = side.as_array().unwrap();
        bytes.extend((side.len() as u64).to_be_bytes());
        for row in side {
            for name in ["subject", "subject_kind"] {
                push(&mut bytes, Some(row[name].as_str().unwrap().as_bytes()));
            }
        }
        let hash = Sha256::digest(&bytes);
        hash.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

fn push(bytes: &mut Vec<u8>, value: Option<&[u8]>) {
    let Some(value) = value else {
        return bytes.push(0);
    };
    bytes.push(1);
    bytes.extend((value.len() as u64).to_be_bytes());
    bytes.extend(value);
}

fn of_hex(text: &str) -> Vec<u8> {
    let digits = text.as_bytes().chunks(2);
    let byte = |pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap();
    digits.map(byte).collect()
}

/// The names of an export, in the order of the file.
fn names() -> Vec<&'static str> {
    { COVERED.split_whitespace() }
        .chain(["side_subjects", "hash"])
        .collect()
}

pub(super) fn of_json_lines(text: &str) -> Vec<Read> {
    assert!(text.is_empty() || text.ends_with('\n'));
    let read = |line: &str| {
        let entry: Json = serde_json::from_str(line).unwrap();
        // The parser does not keep the order of the names.
        let places = names()
            .into_iter()
            .map(|name| line.find(&format!("\"{name}\":")).unwrap());
        assert!(places.is_sorted(), "{line}");
        assert_eq!(entry.as_object().unwrap().len(), names().len());
        let value = |name: &str| match &entry[name] {
            Json::Null => None,
            Json::Number(number) => Some(number.to_string()),
            Json::String(text) => Some(text.clone()),
            list @ Json::Array(_) if name == "side_subjects" => Some(list.to_string()),
            other => panic!("{name} is {other}"),
        };
        let named = |name: &str| (name.to_owned(), value(name));
        Read(names().into_iter().map(named).collect())
    };
    text.lines().map(read).collect()
}

pub(super) fn of_csv(text: &str) -> Vec<Read> {
    let mut rows = rows_of(text).into_iter();
    assert_eq!(rows.next().unwrap(), names());
    let value = |cell: String| match cell.strip_prefix('\'') {
        Some(rest) => Some(rest.to_owned()),
        None => Some(cell).filter(|cell| !cell.is_empty()),
    };
    let read = |row: Vec<String>| {
        assert_eq!(row.len(), names().len());
        let named = |(name, cell): (&str, String)| (name.to_owned(), value(cell));
        Read(names().into_iter().zip(row).map(named).collect())
    };
    rows.map(read).collect()
}

/// The cells of each row, as RFC 4180 has them.
pub(super) fn rows_of(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let (mut row, mut cell) = (Vec::new(), String::new());
    let mut letters = text.chars().peekable();
    let mut is_quoted = false;
    while let Some(letter) = letters.next() {
        match letter {
            '"' if is_quoted && letters.peek() == Some(&'"') => cell.extend(letters.next()),
            '"' if is_quoted => is_quoted = false,
            letter if is_quoted => cell.push(letter),
            '"' => {
                assert!(cell.is_empty(), "a quote inside of {cell}");
                is_quoted = true;
            }
            ',' => row.push(std::mem::take(&mut cell)),
            '\r' => {
                assert_eq!(letters.next(), Some('\n'));
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            '\n' => panic!("a line feed on its own after {cell}"),
            letter => cell.push(letter),
        }
    }
    assert!(
        row.is_empty() && cell.is_empty() && !is_quoted,
        "no end of a row"
    );
    rows
}
