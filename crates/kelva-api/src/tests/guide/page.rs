//! A page of the guide, taken apart into what a reader sends, what the page says comes back, and the words between.

use std::collections::BTreeSet;
use std::fs;
use std::mem;
use std::path::Path;

use serde_json::Value as Json;

use super::shell::{Request, Shell};

/// The folder of the pages, from this crate.
const FOLDER: &str = "../../guide/src/content/docs/api";

/// How a comment begins that keeps the block after it from being tested.
const MARK: &str = "<!-- untested";

/// What else a person can do about a block that fails.
pub const OR_SKIP: &str =
    "correct the block, or leave it out with `<!-- untested: why -->` on the line before it";

/// A page of the guide.
#[derive(Debug)]
pub struct Page {
    /// The name of its file.
    pub name: String,
    /// The blocks, in their order.
    pub steps: Vec<Step>,
    /// What stands outside the blocks.
    passages: Vec<Passage>,
}

/// A paragraph, an entry of a list or a row of a table, in one line.
#[derive(Debug)]
struct Passage {
    /// Where it begins on the page.
    line: usize,
    text: String,
}

/// What a block of a page shows.
#[derive(Debug)]
pub enum Step {
    Request(Request),
    Answer(Shown),
    /// A request that is not sent, and the page says why.
    Skipped,
}

/// An answer as a page shows it.
#[derive(Debug)]
pub struct Shown {
    /// Where it begins on the page.
    pub line: usize,
    pub json: Json,
}

/// A table that explains the words of its first column.
#[derive(Debug)]
pub struct Table<'a> {
    /// Where it begins on the page.
    pub line: usize,
    /// What stands over that column.
    pub header: &'a str,
    /// What stands in it.
    pub cells: Vec<&'a str>,
}

/// Every page about the API.
pub fn pages() -> Vec<Page> {
    pages_in(&Path::new(env!("CARGO_MANIFEST_DIR")).join(FOLDER))
        .unwrap_or_else(|wrong| panic!("{wrong}"))
}

/// The page in the file with this name.
pub fn page(name: &str) -> Page {
    let found = pages().into_iter().find(|page| page.name == name);
    found.unwrap_or_else(|| panic!("{FOLDER} has no page {name}"))
}

/// Every page in this folder, in the order of their names.
///
/// # Errors
///
/// When there is none, and when something is there that is not read.
pub fn pages_in(folder: &Path) -> Result<Vec<Page>, String> {
    let entries = fs::read_dir(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let mut names: Vec<_> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        // What the system of whoever works here leaves in a folder.
        .filter(|name| !name.starts_with('.'))
        .collect();
    names.sort();
    if names.is_empty() {
        return Err(format!("{} has no page", folder.display()));
    }
    let read = |name: String| {
        let path = folder.join(&name);
        if !name.ends_with(".md") || !path.is_file() {
            return Err(format!(
                "{name}: the tests read only pages in files that end in .md"
            ));
        }
        Page::read(&name, &fs::read_to_string(path).unwrap())
    };
    names.into_iter().map(read).collect()
}

impl Page {
    /// Takes the text of a page apart.
    ///
    /// # Errors
    ///
    /// What the tests cannot read, with the page and the line. Nothing is left out without a word.
    pub fn read(name: &str, text: &str) -> Result<Self, String> {
        let (mut steps, mut passages) = (Vec::new(), Vec::<Passage>::new());
        let mut shell = Shell::default();
        let (mut is_marked, mut goes_on) = (false, false);
        let mut lines = (1..).zip(text.lines());
        while let Some((number, line)) = lines.next() {
            let wrong = |what: &str| Err(format!("{name}:{number}: {what}"));
            let indent = indent(line);
            let line = line.trim();
            let Some(fence) = line.strip_prefix("```") else {
                if is_marked {
                    return wrong(
                        "no block begins here, and the comment that skips one stands right before it",
                    );
                }
                if line.contains("~~~") || line.contains("curl ") && line.contains("://") {
                    return wrong(
                        "a request or an answer stands in a block, which begins with ``` at the start of a line",
                    );
                }
                if line.contains("``") {
                    return wrong(
                        "a block begins with ``` at the start of a line, and words stand between single backticks",
                    );
                }
                is_marked = line.starts_with(MARK);
                if is_marked {
                    if reason(line).is_none_or(str::is_empty) {
                        return wrong("a block is skipped for a reason: <!-- untested: why -->");
                    }
                } else if !line.starts_with('|') && line.contains('|') && is_under_a_header(line) {
                    return wrong("each row of a table begins with `|`");
                } else if line.is_empty() {
                    // The next line begins something new.
                } else if let Some(passage) = passages.last_mut()
                    && goes_on
                    && !begins_a_passage(line)
                {
                    passage.text.extend([" ", line]);
                } else {
                    let text = line.to_owned();
                    passages.push(Passage { line: number, text });
                }
                goes_on = !line.is_empty() && !is_marked;
                continue;
            };
            goes_on = false;
            let mut block = String::new();
            loop {
                match lines.next() {
                    Some((_, line)) if line.trim() == "```" => break,
                    Some((_, line)) => {
                        block.push_str(&line[self::indent(line).min(indent)..]);
                        block.push('\n');
                    }
                    None => return wrong("this block does not end"),
                }
            }
            let first = number + 1;
            // A title or the like can follow the language.
            match fence.split_whitespace().next().unwrap_or_default() {
                "bash" if mem::take(&mut is_marked) => steps.push(Step::Skipped),
                _ if mem::take(&mut is_marked) => {}
                "bash" => {
                    let requests = shell.run(&block, first);
                    let requests = requests
                        .map_err(|(line, what)| format!("{name}:{line}: {what}; {OR_SKIP}"))?;
                    steps.extend(requests.into_iter().map(Step::Request));
                }
                "json" => match Shown::read(&block, first) {
                    Ok(shown) => steps.push(Step::Answer(shown)),
                    Err(error) => return wrong(&format!("this is no JSON: {error}; {OR_SKIP}")),
                },
                language => {
                    return wrong(&format!(
                        "the tests read blocks of `bash` and `json`, and not of `{language}`; {OR_SKIP}"
                    ));
                }
            }
        }
        if is_marked {
            return Err(format!(
                "{name}: the comment at the end skips a block, and none follows"
            ));
        }
        let is_open = |passage: &&Passage| passage.text.matches('`').count() % 2 == 1;
        if let Some(Passage { line, .. }) = passages.iter().find(is_open) {
            return Err(format!(
                "{name}:{line}: a backtick in the paragraph, entry or row that begins here has no other one"
            ));
        }
        Ok(Self {
            name: name.to_owned(),
            steps,
            passages,
        })
    }

    pub fn requests(&self) -> impl Iterator<Item = &Request> {
        self.steps.iter().filter_map(|step| match step {
            Step::Request(request) => Some(request),
            Step::Answer(_) | Step::Skipped => None,
        })
    }

    /// The words outside the blocks in one line.
    pub fn prose(&self) -> String {
        let words: Vec<_> = self.passages.iter().map(|passage| &*passage.text).collect();
        words.join(" ")
    }

    /// Everything that stands between backticks outside the blocks, with the line that its passage begins on.
    pub fn quoted(&self) -> impl Iterator<Item = (usize, &str)> {
        let passages = self.passages.iter();
        passages.flat_map(|passage| quoted(&passage.text).map(|words| (passage.line, words)))
    }

    pub fn tables(&self) -> Vec<Table<'_>> {
        let rows = self.passages.iter().filter_map(|passage| {
            let cell = passage.text.strip_prefix('|')?.split('|').next()?;
            Some((passage.line, cell.trim()))
        });
        let rows: Vec<_> = rows.collect();
        let tables = rows.chunk_by(|(above, _), (below, _)| above + 1 == *below);
        let tables = tables.map(|rows| Table {
            line: rows[0].0,
            header: rows[0].1,
            // The line under the header has dashes.
            cells: rows.iter().skip(2).map(|(_, cell)| *cell).collect(),
        });
        tables.collect()
    }

    /// The word that each entry begins with in the list after the paragraph with these words.
    pub fn list_after(&self, words: &str) -> BTreeSet<&str> {
        let mut passages = self.passages.iter().map(|passage| &*passage.text);
        assert!(
            passages.any(|passage| passage.contains(words)),
            "{} does not say: {words} (if it says so in other words, change the test of the lists)",
            self.name
        );
        let entries = passages.map_while(|passage| passage.strip_prefix("- "));
        entries.filter_map(|entry| quoted(entry).next()).collect()
    }
}

impl Shown {
    fn read(block: &str, line: usize) -> serde_json::Result<Self> {
        let json = if block.trim_start().starts_with('{') {
            serde_json::from_str(block)?
        } else {
            serde_json::from_str(&format!("{{{block}}}"))?
        };
        Ok(Self { line, json })
    }
}

/// Everything that stands between backticks in `text`.
pub fn quoted(text: &str) -> impl Iterator<Item = &str> {
    text.split('`').skip(1).step_by(2)
}

/// Why a comment skips the block after it.
fn reason(comment: &str) -> Option<&str> {
    let reason = comment.strip_prefix(MARK)?.strip_prefix(':')?;
    Some(reason.strip_suffix("-->")?.trim())
}

/// Whether a line under another one is the next entry of a list or row of a table.
fn begins_a_passage(line: &str) -> bool {
    let number = line.split_once(". ").map(|(number, _)| number);
    let is_step = number.is_some_and(|number| number.parse::<u32>().is_ok());
    is_step || line.starts_with('|') || ["- ", "* ", "+ "].iter().any(|mark| line.starts_with(mark))
}

/// Whether a line has only the dashes under the header of a table.
fn is_under_a_header(line: &str) -> bool {
    line.contains('-') && line.chars().all(|c| "|-: ".contains(c))
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}
