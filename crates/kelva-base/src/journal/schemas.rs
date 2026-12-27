//! Holds the schema of the body of each kind against the one that is checked in. For the tests of the crates only.
//!
//! A crate has them in its folder `journal/`, one file for each kind and nothing else. So a body that somebody changes, a
//! new kind and one that is gone are each a difference that a reviewer sees.

use std::collections::BTreeMap;
use std::path::Path;
use std::{env, fs, io};

use serde_json::Value;

/// Set this to write the files anew instead of comparing them.
const WRITE: &str = "KELVA_WRITE_JOURNAL_SCHEMAS";

/// The test that the list of each crate has, which is what [`journal_kinds!`](crate::journal_kinds) makes.
///
/// `crate_name` is that of the crate as cargo knows it, and `folder` where its `Cargo.toml` is. `schemas` has each kind
/// of its list with the schema that the type of its body gives.
///
/// # Errors
///
/// When the files are not those of the list, in words for whoever has changed one of the two.
pub fn hold(
    crate_name: &str,
    folder: &str,
    schemas: impl IntoIterator<Item = (&'static str, Value)>,
) -> Result<(), String> {
    let folder = Path::new(folder).join("journal");
    let expected = texts(crate_name, schemas)?;
    if env::var_os(WRITE).is_some() {
        write(&folder, &expected).map_err(|error| format!("{}: {error}", folder.display()))?;
    }
    let differences = differences(&folder, &expected);
    if differences.is_empty() {
        return Ok(());
    }
    Err(format!(
        "the schemas in {} are out of date: {}. Look whether the change is meant, and write them anew with {WRITE}=1 \
         cargo nextest run -p {crate_name} each_kind_of_an_entry",
        folder.display(),
        differences.join(", ")
    ))
}

/// The text of the file of each kind, by its name.
pub(super) fn texts(
    crate_name: &str,
    schemas: impl IntoIterator<Item = (&'static str, Value)>,
) -> Result<BTreeMap<String, String>, String> {
    let first = crate_name.trim_start_matches("kelva-");
    let mut texts = BTreeMap::new();
    for (kind, mut schema) in schemas {
        if kind.split('.').next() != Some(first) {
            return Err(format!("the first word of {kind} is not {first}"));
        }
        // The name of the type is nobody's business.
        schema["title"] = kind.into();
        let text = format!("{schema:#}\n");
        if text.contains("](") || text.contains("[`") {
            return Err(format!("a comment on the body of {kind} has a link"));
        }
        if texts.insert(format!("{kind}.json"), text).is_some() {
            return Err(format!("{kind} is there twice"));
        }
    }
    Ok(texts)
}

/// The names of the files that are missing, that are others, and that belong to no kind.
pub(super) fn differences(folder: &Path, expected: &BTreeMap<String, String>) -> Vec<String> {
    let is_it = |(name, text): &(&String, &String)| {
        fs::read_to_string(folder.join(name)).is_ok_and(|there| there == **text)
    };
    let others = expected.iter().filter(|it| !is_it(it));
    let others = others.map(|(name, _)| name.clone());
    others.chain(without_a_kind(folder, expected)).collect()
}

pub(super) fn write(folder: &Path, expected: &BTreeMap<String, String>) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    for name in without_a_kind(folder, expected) {
        fs::remove_file(folder.join(name))?;
    }
    let mut files = expected.iter();
    files.try_for_each(|(name, text)| fs::write(folder.join(name), text))
}

fn without_a_kind(folder: &Path, expected: &BTreeMap<String, String>) -> Vec<String> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let files = files.map(|file| file.file_name().to_string_lossy().into_owned());
    files.filter(|name| !expected.contains_key(name)).collect()
}
