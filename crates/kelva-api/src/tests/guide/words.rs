//! What a page says between its blocks, held against what decides it: the OpenAPI document, which is written from the
//! types of the answers, for the words, and the constants of the code for the figures.
//!
//! A field between backticks where another field of the API should stand is not noticed: a word alone does not say
//! where it belongs. Write it with the field that it is in, such as `ends.at`, and that is checked. Neither is a new
//! figure noticed that nobody adds to [`figures`].

use std::collections::BTreeSet;
use std::time::Duration;

use kelva_points::command::{DEFAULT_LEASE, LONGEST_LEASE, Level, LevelTable, RequestKey};
use serde_json::{Map, Value as Json};

use super::page::{Page, quoted};
use super::shell::Request;
use super::{COMMANDS, READING};
use crate::COMMANDS_PER_MINUTE;
use crate::catalog::{OPERATIONS, Place};
use crate::limits::{LONGEST_PAGE, Limits, MOST_HEAD_BYTES, MOST_HEAD_FIELDS, PAGE};
use crate::problem::Code;
use crate::stream::message::KINDS;
use crate::tests::document;

pub type Words<'a> = BTreeSet<&'a str>;

type Part = &'static Map<String, Json>;

/// Every word that can stand in what some operations take and give.
pub struct Vocabulary {
    /// The schemas, and whatever else the document says of the operations.
    parts: Vec<Part>,
    /// The parameters of the query.
    query: Words<'static>,
}

impl Vocabulary {
    /// Of the operations that a page asks for, or of all when it asks for none.
    pub fn of(page: &Page) -> Self {
        // A path that the API does not have fails where the request is sent.
        let asked = page.requests().filter_map(Request::operation);
        let mut operations: Vec<_> = asked.collect();
        if operations.is_empty() {
            operations.extend(OPERATIONS);
        }
        let (mut parts, mut seen) = (Vec::new(), BTreeSet::new());
        for operation in &operations {
            gather(document::described(operation), &mut seen, &mut parts);
        }
        let parameters = operations.iter().flat_map(|operation| operation.parameters);
        let query = parameters.filter(|parameter| parameter.place == Place::Query);
        Self {
            parts,
            query: query.map(|parameter| parameter.name).collect(),
        }
    }

    /// The words that can stand in a field, such as `state.is`.
    pub fn of_field(&self, path: &str) -> Words<'static> {
        self.at(path).into_iter().flat_map(constants).collect()
    }

    /// What can stand in a field: nothing when there is no such field.
    fn at(&self, path: &str) -> Vec<Part> {
        let mut parts = self.parts.clone();
        for name in path.split('.') {
            let fields = parts
                .iter()
                .filter_map(|part| part.get("properties")?.get(name));
            parts = fields.flat_map(cases).collect();
        }
        parts
    }

    /// The fields beside `is` where that is `word`.
    pub fn fields_beside(&self, word: &str) -> Words<'static> {
        let has_it = |part: &&Part| {
            part.get("properties")
                .is_some_and(|fields| fields["is"]["const"] == word)
        };
        let found = self.parts.iter().filter(has_it);
        let fields = found.flat_map(|part| part["properties"].as_object().unwrap().keys());
        fields
            .map(|name| &**name)
            .filter(|name| *name != "is")
            .collect()
    }

    fn all(&self) -> Words<'static> {
        let named = ["properties", "x-messages"];
        let named = self
            .parts
            .iter()
            .flat_map(|part| named.map(|key| part.get(key)));
        let names = named
            .flatten()
            .filter_map(Json::as_object)
            .flat_map(Map::keys);
        let constants = self.parts.iter().flat_map(|part| constants(part));
        names.map(|name| &**name).chain(constants).collect()
    }
}

/// Everything in a part of the document, and in the schemas that it refers to.
fn gather(part: &'static Json, seen: &mut Words<'static>, parts: &mut Vec<Part>) {
    match part {
        Json::Object(part) => {
            parts.push(part);
            if let Some(place) = part.get("$ref").and_then(Json::as_str)
                && seen.insert(place)
            {
                gather(referred(place), seen, parts);
            }
            part.values().for_each(|part| gather(part, seen, parts));
        }
        Json::Array(all) => all.iter().for_each(|part| gather(part, seen, parts)),
        _ => {}
    }
}

/// A schema with each of its cases, wherever they stand. Those of a list are the ones of its entries.
fn cases(schema: &'static Json) -> Vec<Part> {
    let Some(part) = schema.as_object() else {
        return Vec::new();
    };
    let place = part.get("$ref").and_then(Json::as_str);
    let others = ["oneOf", "anyOf"].map(|key| part.get(key).and_then(Json::as_array));
    let others = others.into_iter().flatten().flatten();
    let others = others.chain(place.map(referred)).chain(part.get("items"));
    [part].into_iter().chain(others.flat_map(cases)).collect()
}

fn referred(place: &str) -> &'static Json {
    let place = place.strip_prefix('#').unwrap();
    document::plain().pointer(place).unwrap()
}

/// The words that a schema allows itself.
fn constants(part: Part) -> impl Iterator<Item = &'static str> {
    let one = part.get("const").into_iter();
    let many = part
        .get("enum")
        .and_then(Json::as_array)
        .into_iter()
        .flatten();
    one.chain(many).filter_map(Json::as_str)
}

/// Words between backticks that look like one of the API and belong to something else.
const OTHERS: [&str; 6] = ["true", "false", "null", "localhost", "curl", "uuidgen"];

/// The words between backticks that look like one of the API and are none.
pub fn unknown_words(page: &Page) -> Vec<String> {
    let vocabulary = Vocabulary::of(page);
    let words = vocabulary.all();
    let is_wrong = |quoted: &str| {
        if let Some(name) = quoted.strip_prefix('?') {
            return !name
                .strip_suffix('=')
                .is_some_and(|name| vocabulary.query.contains(name));
        }
        let is_name = quoted.starts_with(|c: char| c.is_ascii_lowercase())
            && quoted
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_.".contains(c));
        let is_known = if quoted.contains('.') {
            !vocabulary.at(quoted).is_empty()
        } else {
            words.contains(quoted)
        };
        is_name && !is_known && !OTHERS.contains(&quoted)
    };
    let wrong = page.quoted().filter(|(_, word)| is_wrong(word));
    let wrong = wrong.map(|(line, word)| {
        let name = &page.name;
        format!(
            "{name}:{line}: the API has no `{word}` here; a word of something else goes into `OTHERS` in `words.rs`"
        )
    });
    wrong.collect()
}

/// The tables that have every word of their field, wherever they stand.
const WHOLE: [&str; 3] = ["quality", "event_log.is", "stored_state.code"];

/// What is wrong in the tables that explain words.
pub fn wrong_tables(page: &Page) -> Vec<String> {
    let vocabulary = Vocabulary::of(page);
    let mut wrong = Vec::new();
    for table in page.tables() {
        let header = table.header;
        let at = format!("{}:{}", page.name, table.line);
        let field = quoted(header).next();
        let (known, is_whole) = match (field, header) {
            (Some(field), _) => (vocabulary.of_field(field), WHOLE.contains(&field)),
            (None, "Message") => (KINDS.iter().map(|(name, _)| *name).collect(), true),
            // Its numbers are among the figures.
            (None, "Status") => continue,
            _ => {
                wrong.push(format!(
                    "{at}: say in `wrong_tables` in `words.rs` what the words under {header} are"
                ));
                continue;
            }
        };
        // One that has no word between backticks is no word of the field either.
        let bare = table.cells.iter().filter(|cell| !cell.contains('`'));
        let words = table.cells.iter().flat_map(|cell| quoted(cell));
        let listed: Words = words.chain(bare.copied()).collect();
        for word in listed.difference(&known) {
            wrong.push(format!(
                "{at}: {header} is never `{word}` in the API; take the row off"
            ));
        }
        for word in known.difference(&listed).filter(|_| is_whole) {
            wrong.push(format!(
                "{at}: the table of {header} has no `{word}`; add a row for it"
            ));
        }
    }
    wrong
}

/// The sentences of a page that state a figure, with the figures of the code.
///
/// Whoever writes one of them in other words, or a new one, changes it here too.
fn figures(page: &str) -> Vec<String> {
    let limits = Limits::default();
    // One that is no whole number is written with its fraction, and so is on no page.
    let seconds = |time: Duration| time.as_secs_f64();
    let hours = |time| seconds(time) / 3600.0;
    let (streams, connections) = (limits.streams, limits.connections);
    match page {
        COMMANDS => {
            let default = hours(DEFAULT_LEASE);
            let [unknown, ended, failed] = [
                Code::OutcomeUnknown,
                Code::CommandPathEnded,
                Code::WriteFailed,
            ]
            .map(Code::status);
            vec![
                format!("The value goes away by itself after {default} hours, or when"),
                format!(
                    "`operator`, which is priority {} unless",
                    LevelTable::shipped().slot(Level::Operator)
                ),
                format!(
                    "Any text of 1 to {} visible ASCII characters",
                    RequestKey::MAX_LEN
                ),
                format!("Without it the claim lasts {default} hours."),
                format!("The longest is {} days.", hours(LONGEST_LEASE) / 24.0),
                "an answer with the status 200 is a success".to_owned(),
                "| 200 | The node read the value in its slot".to_owned(),
                format!("| {unknown} or {ended} | **Nobody knows.**"),
                format!("| {failed} | The write failed."),
                "With the status 200, `outcome` is".to_owned(),
                format!("When the status is {unknown}, nobody knows"),
                format!("With {ended} and `{}` the", Code::CommandPathEnded.as_str()),
                format!("The node takes {COMMANDS_PER_MINUTE} commands in a minute"),
                format!(
                    "At most {} wait for that, each for {} seconds at most.",
                    limits.waiting_commands,
                    seconds(limits.turn_time)
                ),
                format!("when they hold all {connections} connections."),
            ]
        }
        READING => vec![
            match seconds(limits.tick) {
                1.0 => "The node looks once a second.".to_owned(),
                tick => format!("The node looks every {tick} seconds."),
            },
            format!("A page has {PAGE} points."),
            format!("for another length, from 1 to {LONGEST_PAGE}."),
            format!("It comes every {} seconds.", seconds(limits.heartbeat)),
            format!("when more than {PAGE} events at the end cannot be read"),
            format!(
                "noticed after up to {} seconds.",
                seconds(limits.store_time + limits.tick)
            ),
            format!(
                "When nothing comes for {} seconds,",
                seconds(limits.heartbeat * 2)
            ),
            format!("takes nothing for {} seconds.", seconds(limits.slow_reader)),
            format!(
                "whose head is over {} KiB or {MOST_HEAD_FIELDS} lines",
                MOST_HEAD_BYTES / 1024
            ),
            format!(
                "no whole request head within {} seconds",
                seconds(limits.head_time)
            ),
            format!("At most {streams} streams and {connections} connections are open"),
            format!("lasts {} seconds at most.", seconds(limits.request_time)),
        ],
        _ => Vec::new(),
    }
}

/// The figures of the code that the page does not state.
pub fn wrong_figures(page: &Page) -> Vec<String> {
    let (name, prose) = (&page.name, page.prose());
    let sentences = figures(name).into_iter();
    let missing = sentences.filter(|sentence| !prose.contains(sentence));
    let missing = missing.map(|sentence| {
        format!(
            "{name} does not say: {sentence} (correct the figure, or change `figures` in `words.rs` to the new words)"
        )
    });
    missing.collect()
}
