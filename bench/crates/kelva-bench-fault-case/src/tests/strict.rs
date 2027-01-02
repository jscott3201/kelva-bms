//! What the strict reader of JSON finds, and the file itself.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use kelva_base::strict_json::{self, Bounds};
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::{Index, select};

use super::{PLAIN, place, rows, with};
use crate::{Case, ErrorName};

const MOST: usize = 1024 * 1024;
const BOUNDS: Bounds = Bounds {
    bytes: MOST,
    levels: 8,
    repeated_keys: 0,
};

/// Each row changes one thing in `PLAIN`: the line and the kind of the mistake, what is replaced, and by what.
const MISTAKES: &str = r#"
25 TooDeep | 0.3 | [[[[9]]]]
11 Comment | "seed" | /* a */ "seed"
11 CommaAfterTheLast | "seed": 7 | "seed": 7,
11 CommaMissing | 86400, | 86400
11 ColonMissing | "seed": | "seed"
11 KeyIsNoText | "seed" | seed
 4 UnknownEscape | The outdoor | \x
 4 HalfOfAPair | The outdoor | \ud800
 4 HalfOfAPair | The outdoor | \udc00\ud800
11 NumberForm | "seed": 7 | "seed": 07
11 NoValue | "seed": 7 | "seed": NaN
"#;

#[test]
fn each_mistake_of_the_strict_reader_is_told_with_its_line_and_no_pointer() {
    let cut = PLAIN.find("winter").unwrap();
    let mut texts = vec![
        ("1 TooLong", format!("{PLAIN}{}", " ".repeat(MOST))),
        ("1 ByteOrderMark", format!("\u{feff}{PLAIN}")),
        ("1 Empty", String::new()),
        ("1 Empty", " \n\n".to_owned()),
        ("1 NotAnObject", format!("[{PLAIN}]")),
        ("9 EndsEarly", PLAIN[..cut].to_owned()),
        ("78 BehindTheObject", format!("{PLAIN}{{}}")),
        ("4 ControlInText", with(PLAIN, "The outdoor", "a\tb")),
    ];
    for [expected, old, new] in rows(MISTAKES) {
        texts.push((expected, with(PLAIN, old, new)));
    }
    let mut bytes: Vec<_> = texts
        .into_iter()
        .map(|(it, text)| (it, text.into_bytes()))
        .collect();
    bytes.push(("79 NotUtf8", [PLAIN.as_bytes(), b"\n\xff"].concat()));
    let mut met = HashSet::new();
    for (expected, text) in bytes {
        let mistake = strict_json::read(&text, BOUNDS).unwrap_err();
        assert_eq!(format!("{} {:?}", mistake.line, mistake.kind), expected);
        let (line, kind) = expected.split_once(' ').unwrap();
        let name = if kind == "TooLong" {
            "file-too-large"
        } else {
            "not-json"
        };
        assert_eq!(
            outcome(Case::parse(&text)),
            format!("{line} {name} "),
            "{kind}"
        );
        met.insert(kind);
    }
    assert_eq!(met.len(), 18, "every kind but that of a repeated key");
    let again = with(PLAIN, "\"seed\": 7", "\"seed\": 7, \"s\\u0065ed\": 7");
    assert_eq!(place(&again), "11 not-json ");
    // The number is in the file, in `equipment`, in an item, in `facts` and in a fact, so that this is the eighth level.
    let deepest = with(PLAIN, "0.3", "[[[9]]]");
    assert_eq!(
        place(&deepest),
        "25 bad-value /equipment/0/facts/share/value"
    );
}

/// A folder that is gone when the test ends.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("kelva-fault-case-{}-{number}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        // One that a killed test of an earlier process with this number left behind.
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir(&folder).unwrap();
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn outcome(read: Result<Case, crate::CaseError>) -> String {
    match read {
        Ok(case) => case.id,
        Err(error) => format!("{} {} {}", error.line, error.name, error.pointer),
    }
}

#[test]
fn a_file_is_read_up_to_its_largest_size_and_has_the_name_of_its_id() {
    let folder = Folder::new();
    let filled = |size: usize| format!("{PLAIN}{}", " ".repeat(size - PLAIN.len()));
    // Nobody looks into a file that is too large, so a mistake in it is not told.
    let broken = filled(MOST + 1).replace('{', "[");
    let good = "cold-office.case.json";
    for (expected, name, text) in [
        ("cold-office", good, PLAIN),
        ("cold-office", good, &filled(MOST)),
        ("1 file-too-large ", good, &filled(MOST + 1)),
        ("1 file-too-large ", good, &broken),
        ("1 not-json ", good, ""),
        ("40 not-json ", good, PLAIN.split_once("\"f1").unwrap().0),
        ("3 bad-value /id", "warm-office.case.json", PLAIN),
        ("3 bad-value /id", "cold-office.json", PLAIN),
        ("3 bad-value /id", "Cold-office.case.json", PLAIN),
        // The name is the last thing that is looked at.
        (
            "75 bad-interval /offered_fix/ends_s",
            "other.case.json",
            &with(PLAIN, "200000", "1"),
        ),
    ] {
        let path = folder.0.join(name);
        fs::write(&path, text).unwrap();
        assert_eq!(outcome(Case::read(&path)), expected, "{name}");
    }
}

#[test]
fn what_is_no_file_is_refused_and_a_pipe_is_not_waited_for() {
    let folder = Folder::new();
    let pipe = folder.0.join("pipe.case.json");
    let made = Command::new("mkfifo").arg(&pipe).status().unwrap();
    assert!(made.success());
    for path in [
        folder.0.join("gone.case.json"),
        folder.0.clone(),
        PathBuf::new(),
        pipe,
    ] {
        assert_eq!(outcome(Case::read(&path)), "1 cannot-read ", "{path:?}");
    }
}

/// One change: where, whether a byte is put in, changed or taken out, and the byte, which is often one of JSON's own.
fn change() -> impl Strategy<Value = (Index, u8, u8)> {
    let of_json = select(br#"{}[]",:\0919eu -/"#.to_vec());
    (any::<Index>(), 0..3_u8, prop_oneof![any::<u8>(), of_json])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4_000))]

    /// A good case with up to three bytes changed, put in or taken out, or cut off, and noise.
    #[test]
    fn any_text_ends_with_a_case_or_an_error_that_agrees_with_the_strict_reader(
        changes in vec(change(), 0..4),
        cut in prop::option::weighted(0.1, any::<Index>()),
        noise in prop::option::weighted(0.1, vec(any::<u8>(), 0..200)),
    ) {
        let mut bytes = noise.unwrap_or_else(|| PLAIN.as_bytes().to_vec());
        for (at, how, byte) in changes {
            let at = at.index(bytes.len() + 1);
            match how {
                0 => bytes.insert(at, byte),
                1 if at < bytes.len() => bytes[at] = byte,
                _ if at < bytes.len() => drop(bytes.remove(at)),
                _ => bytes.push(byte),
            }
        }
        if let Some(cut) = cut {
            bytes.truncate(cut.index(bytes.len() + 1));
        }
        let error = Case::parse(&bytes).err();
        let found = error.as_ref().map(|error| (error.name, error.line));
        let strict = match strict_json::read(&bytes, BOUNDS) {
            Ok(document) => document.refusing_repeated_keys().map(drop).map_err(|again| again.line),
            Err(mistake) => Err(mistake.line),
        };
        match strict {
            Err(line) => prop_assert_eq!(found, Some((ErrorName::NotJson, line))),
            Ok(()) => prop_assert!(!matches!(found, Some((ErrorName::NotJson | ErrorName::FileTooLarge, _)))),
        }
    }
}
