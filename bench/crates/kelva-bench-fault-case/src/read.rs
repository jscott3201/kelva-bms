//! From the file to the case, in the order that the [crate] names.

use std::ffi::OsStr;
use std::fs::{self, File, Metadata};
use std::io::{self, Read};
use std::path::Path;

use kelva_base::strict_json::{self, Bounds, Mistake, MistakeKind};

use crate::ErrorName::{BadValue, CannotRead, FileTooLarge, NotAllowed, NotJson, WrongSchema};
use crate::error::shown;
use crate::units::Points;
use crate::{Case, CaseError, Source};
use fields::{At, LONGEST_TEXT, Object};

mod answers;
mod context;
mod equipment;
mod faults;
mod fields;
mod readings;
mod source;
pub(crate) mod words;

/// The one schema that is read.
const SCHEMA: &str = "ocl/fault-case/v1";

/// What the format takes. The first key that is there twice is told also when none is kept.
const BOUNDS: Bounds = Bounds {
    bytes: 1024 * 1024,
    levels: 8,
    repeated_keys: 0,
};

impl Case {
    /// Reads the file `<id>.case.json` at `path`.
    ///
    /// # Errors
    ///
    /// The first mistake. A file with another name than its id is a [`BadValue`] of the id.
    pub fn read(path: &Path) -> Result<Self, CaseError> {
        let refused = |_| At::file(1).error(CannotRead, "a file that can be read");
        let bytes = bytes_of(path).map_err(refused)?;
        case(&bytes, path.file_name(), Points::of_the_library())
    }

    /// Reads a case that is no file, so that nothing says which name it has to have.
    ///
    /// # Errors
    ///
    /// The first mistake.
    pub fn parse(bytes: &[u8]) -> Result<Self, CaseError> {
        case(bytes, None, Points::of_the_library())
    }
}

/// The bytes of the regular file at `path`, and at most one more than a case can have.
fn bytes_of(path: &Path) -> io::Result<Vec<u8>> {
    let is_file = |found: Metadata| match found.is_file() {
        true => Ok(()),
        false => Err(io::Error::other("no regular file")),
    };
    // Before it is opened, because to open a pipe waits for somebody who writes. And after, in case that it was replaced. A
    // pipe that takes the place of the file between the two still makes it wait.
    is_file(fs::metadata(path)?)?;
    let file = File::open(path)?;
    is_file(file.metadata()?)?;
    let mut bytes = Vec::new();
    file.take(BOUNDS.bytes as u64 + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Reads a case from `bytes`, with the units that `points` have, if the dictionaries could be read.
pub(crate) fn case(
    bytes: &[u8],
    file_name: Option<&OsStr>,
    points: Option<&Points>,
) -> Result<Case, CaseError> {
    let document = strict_json::read(bytes, BOUNDS).map_err(no_json)?;
    let object = document.refusing_repeated_keys().map_err(|again| {
        let expected = format!(
            "each key once, and \"{}\" is there twice",
            shown(&again.key)
        );
        At::file(again.line).error(NotJson, expected)
    })?;
    let file = At::file(object.line);
    let case = Object::new(file, &object);
    let schema = case.need_or("schema", WrongSchema, SCHEMA)?;
    if schema.raw_text() != Some(SCHEMA) {
        return schema.refuse(WrongSchema, SCHEMA);
    }
    answers::none_in(file, &object)?;
    let needed = "schema id title source clock equipment faults";
    case.has_only(needed, "readings context offered_fix", "")?;
    let points = points.ok_or_else(|| file.error(CannotRead, "the library's dictionaries"))?;

    let id = case.need("id")?;
    let its_id = id.id()?;
    let title = case.need("title")?.text(LONGEST_TEXT)?;
    let source = source::source(case.need("source")?)?;
    let is_simulated = matches!(source, Source::Simulated(_));
    let clock = source::clock(case.need("clock")?)?;
    let equipment = equipment::equipment(case.need("equipment")?)?;
    let setting = faults::Setting {
        points,
        equipment: &equipment,
        is_simulated,
        duration_s: clock.duration_s,
    };
    let faults = setting.faults(case.need("faults")?)?;
    let readings = case.maybe("readings", |field| match is_simulated {
        true => readings::readings(field, points, &equipment),
        false => field.refuse(NotAllowed, "no readings in a recorded case"),
    })?;
    let context = case.maybe("context", context::lines)?.unwrap_or_default();
    let offered_fix = |field| context::offered_fix(field, &equipment, clock.duration_s);
    let offered_fix = case.maybe("offered_fix", offered_fix)?;
    let name = format!("{its_id}.case.json");
    if file_name.is_some_and(|its| its != OsStr::new(&name)) {
        return id.refuse(BadValue, "the file's name without .case.json");
    }
    Ok(Case {
        id: its_id,
        title,
        source,
        clock,
        equipment,
        faults,
        readings,
        context,
        offered_fix,
    })
}

/// The error for a text that the strict reader refuses. There is no field yet, so it has the line alone.
fn no_json(mistake: Mistake) -> CaseError {
    let found = match mistake.kind {
        MistakeKind::TooLong => {
            let expected = format!("at most {} bytes", BOUNDS.bytes);
            return At::file(1).error(FileTooLarge, expected);
        }
        MistakeKind::NotUtf8 => "these bytes are no UTF-8",
        MistakeKind::ByteOrderMark => "the file begins with a byte order mark",
        MistakeKind::Empty => "the file is empty",
        MistakeKind::NotAnObject => "the file begins with something else than {",
        MistakeKind::EndsEarly => "the file ends before its object does",
        MistakeKind::BehindTheObject => "something stands behind the object",
        MistakeKind::TooDeep => "objects and lists stand in one another more than 8 levels deep",
        MistakeKind::Comment => "a comment stands here",
        MistakeKind::CommaAfterTheLast => "a comma stands behind the last entry",
        MistakeKind::CommaMissing => "a comma is missing before this",
        MistakeKind::ColonMissing => "a colon is missing behind a key",
        MistakeKind::KeyIsNoText => "a key is no text in double quotation marks",
        MistakeKind::ControlInText => "a text has a line end, a tab or another control character",
        MistakeKind::UnknownEscape => "a text has an escape that JSON does not have",
        MistakeKind::HalfOfAPair => "a text has half of a surrogate pair",
        MistakeKind::NumberForm => "a number is not written as JSON writes one",
        MistakeKind::NoValue => "a value is missing here",
    };
    At::file(mistake.line).error(NotJson, format!("plain JSON, but {found}"))
}
