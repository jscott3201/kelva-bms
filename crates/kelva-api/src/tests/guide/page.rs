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

/// A page of the guide.
#[derive(Debug)]
pub struct Page {
    /// The name of its file.
    pub name: String,
    /// The blocks, in their order.
    pub steps: Vec<Step>,
    /// The lines outside the blocks, without their indentation.
    lines: Vec<String>,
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
    /// Whether the page shows the whole document, and not a few of its fields.
    pub is_whole: bool,
}

/// A table that explains the words of its first column.
#[derive(Debug)]
pub struct Table<'a> {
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
        let (mut steps, mut others) = (Vec::new(), Vec::new());
        let mut shell = Shell::default();
        let mut is_marked = false;
        let mut lines = (1..).zip(text.lines());
        while let Some((number, line)) = lines.next() {
            let wrong = |what: &str| Err(format!("{name}:{number}: {what}"));
            let indent = indent(line);
            let line = line.trim();
            let Some(language) = line.strip_prefix("```") else {
                if is_marked {
                    return wrong(
                        "the comment before this line skips a block, and none begins here",
                    );
                }
                if line.starts_with("~~~") || line.starts_with("curl ") && line.contains("://") {
                    return wrong("a request or an answer stands in a block that begins with ```");
                }
                is_marked = line.starts_with(MARK);
                if !is_marked {
                    others.push(line.to_owned());
                } else if reason(line).is_none_or(str::is_empty) {
                    return wrong("a block is skipped for a reason: <!-- untested: why -->");
                }
                continue;
            };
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
            match language {
                "bash" if mem::take(&mut is_marked) => steps.push(Step::Skipped),
                _ if mem::take(&mut is_marked) => {}
                "bash" => {
                    let requests = shell.run(&block, first);
                    let requests =
                        requests.map_err(|(line, what)| format!("{name}:{line}: {what}"))?;
                    steps.extend(requests.into_iter().map(Step::Request));
                }
                "json" => match Shown::read(&block, first) {
                    Ok(shown) => steps.push(Step::Answer(shown)),
                    Err(error) => return wrong(&format!("this is no JSON: {error}")),
                },
                _ => {
                    return wrong(&format!(
                        "the tests read blocks of `bash` and `json`, and not of `{language}`"
                    ));
                }
            }
        }
        if is_marked {
            return Err(format!(
                "{name}: the comment at the end skips a block, and none follows"
            ));
        }
        Ok(Self {
            name: name.to_owned(),
            steps,
            lines: others,
        })
    }

    pub fn requests(&self) -> impl Iterator<Item = &Request> {
        self.steps.iter().filter_map(|step| match step {
            Step::Request(request) => Some(request),
            Step::Answer(_) | Step::Skipped => None,
        })
    }

    /// The words outside the blocks in one line, without the numbers of the steps.
    pub fn prose(&self) -> String {
        let (mut words, mut last) = (Vec::new(), 0);
        for line in self.lines.iter().filter(|line| !line.is_empty()) {
            let parts = line.split_once(". ");
            let step = parts.and_then(|(number, rest)| Some((number.parse().ok()?, rest)));
            // Any other number at the beginning of a line is a figure, such as the 500 of "1 to 500."
            let step = step.filter(|(number, _)| *number == 1 || *number == last + 1);
            let (number, rest) = step.unwrap_or((last, line));
            last = number;
            words.push(rest);
        }
        words.join(" ")
    }

    pub fn tables(&self) -> Vec<Table<'_>> {
        fn first_cell(line: &str) -> Option<&str> {
            Some(line.strip_prefix('|')?.split('|').next()?.trim())
        }
        let blocks = self.lines.split(|line| !line.starts_with('|'));
        let tables = blocks.filter(|lines| !lines.is_empty()).map(|lines| {
            let mut cells = lines.iter().filter_map(|line| first_cell(line));
            Table {
                header: cells.next().unwrap_or_default(),
                // The line under the header has dashes.
                cells: cells.skip(1).collect(),
            }
        });
        tables.collect()
    }

    /// The word that each entry begins with in the list after the line with these words.
    pub fn list_after(&self, words: &str) -> BTreeSet<&str> {
        let mut lines = self.lines.iter().map(|line| &**line);
        assert!(
            lines.any(|line| line.contains(words)),
            "{} does not say in one line: {words}",
            self.name
        );
        let entries = lines.skip(1).take_while(|line| !line.is_empty());
        let words = entries.filter_map(|line| Some(line.strip_prefix("- `")?.split_once('`')?.0));
        words.collect()
    }
}

impl Shown {
    fn read(block: &str, line: usize) -> serde_json::Result<Self> {
        let is_whole = block.trim_start().starts_with('{');
        let json = if is_whole {
            serde_json::from_str(block)?
        } else {
            serde_json::from_str(&format!("{{{block}}}"))?
        };
        Ok(Self {
            line,
            json,
            is_whole,
        })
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

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}
