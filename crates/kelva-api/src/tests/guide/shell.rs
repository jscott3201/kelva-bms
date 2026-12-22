//! Reads the commands that the pages show: as much of a shell and of curl as they use. Anything more is an error,
//! because a request that nobody reads would be one that nobody tests.

use std::collections::BTreeMap;

use crate::catalog::Operation;
use crate::tests::document;

/// A request as curl sends it.
#[derive(Debug)]
pub struct Request {
    /// Where its command begins on the page.
    pub line: usize,
    /// The address and the port.
    pub host: String,
    /// The path and the query.
    pub target: String,
    /// The headers that the page gives. curl adds others.
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
    /// Whether curl shows what comes as soon as it comes (`-N`).
    pub is_followed: bool,
}

impl Request {
    /// The method, as the OpenAPI document spells it.
    pub fn method(&self) -> &'static str {
        if self.body.is_some() { "post" } else { "get" }
    }

    /// The operation that it is for, if the API has one there.
    pub fn operation(&self) -> Option<&'static Operation> {
        document::find_operation(self.method(), &self.target)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        let mut headers = self.headers.iter();
        let found = headers.find(|(found, _)| found.eq_ignore_ascii_case(name));
        found.map(|(_, value)| &**value)
    }

    /// What curl puts on the wire. Without a `Content-Type` a body goes out as a form, which the node refuses.
    pub fn bytes(&self) -> String {
        let Self { host, target, .. } = self;
        let method = self.method().to_uppercase();
        let mut head = format!(
            "{method} {target} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: curl\r\nAccept: */*\r\n"
        );
        for (name, value) in &self.headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        let Some(body) = &self.body else {
            return head + "\r\n";
        };
        if self.header("Content-Type").is_none() {
            head.push_str("Content-Type: application/x-www-form-urlencoded\r\n");
        }
        format!("{head}Content-Length: {}\r\n\r\n{body}", body.len())
    }

    fn of(line: usize, words: Vec<String>) -> Result<Self, String> {
        let mut words = words.into_iter();
        let command = words.next().unwrap_or_default();
        if command != "curl" {
            return Err(format!(
                "the tests know no command `{command}`: only `curl` and `NAME=$(uuidgen)`"
            ));
        }
        let (mut address, mut headers, mut body, mut is_followed) = (None, Vec::new(), None, false);
        while let Some(word) = words.next() {
            match &*word {
                "-N" => is_followed = true,
                "-H" => {
                    let header = words.next().unwrap_or_default();
                    let parts = header.split_once(':');
                    let parts =
                        parts.map(|(name, value)| (name.to_owned(), value.trim().to_owned()));
                    let parts = parts.filter(|(name, value)| !name.is_empty() && !value.is_empty());
                    headers.push(parts.ok_or_else(|| format!("`-H {header}` gives no header"))?);
                }
                "-d" => {
                    let given = words.next().ok_or("`-d` has no body after it")?;
                    if given.starts_with('@') || body.replace(given).is_some() {
                        return Err("the tests know one `-d`, with the body itself".to_owned());
                    }
                }
                option if option.starts_with('-') => {
                    return Err(format!(
                        "the tests do not know the option `{option}` of curl"
                    ));
                }
                _ if address.is_none() => address = Some(word),
                _ => return Err(format!("`{word}` is a second address")),
            }
        }
        let address = address.ok_or("this command has no address")?;
        // curl makes several addresses of one with brackets or braces, and sends nothing after a `#`.
        let is_plain = |c: char| c.is_ascii_graphic() && !"[]{}#".contains(c);
        let rest = address.strip_prefix("http://");
        let rest = rest.filter(|rest| rest.chars().all(is_plain));
        let split = rest.and_then(|rest| Some(rest.split_at(rest.find('/')?)));
        let (host, target) = split.ok_or_else(|| format!("the tests cannot read `{address}`"))?;
        Ok(Self {
            line,
            host: host.to_owned(),
            target: target.to_owned(),
            headers,
            body,
            is_followed,
        })
    }
}

/// The shell of a reader who types one block of a page after the other.
#[derive(Debug, Default)]
pub struct Shell {
    variables: BTreeMap<String, String>,
    /// How many keys it has made.
    keys: usize,
}

impl Shell {
    /// Reads the commands of a block that begins at line `first`, and gives the requests that they send.
    ///
    /// # Errors
    ///
    /// What the reader does not know, and the line that it is on.
    pub fn run(&mut self, block: &str, first: usize) -> Result<Vec<Request>, (usize, String)> {
        let mut requests = Vec::new();
        let mut rest = block;
        while !rest.is_empty() {
            let line = first + block[..block.len() - rest.len()].matches('\n').count();
            let next = rest.lines().next().unwrap_or_default();
            if next.trim_start().starts_with('#') || self.sets_a_variable(next) {
                rest = rest.split_once('\n').map_or("", |(_, rest)| rest);
                continue;
            }
            let words = self.next_command(&mut rest);
            let words = words.map_err(|what| {
                let read = &block[..block.len() - rest.len()];
                // What was read last may be the end of the line that is wrong.
                let read = read.strip_suffix('\n').unwrap_or(read);
                (first + read.matches('\n').count(), what)
            })?;
            if !words.is_empty() {
                requests.push(Request::of(line, words).map_err(|what| (line, what))?);
            }
        }
        Ok(requests)
    }

    /// Takes a line that gives a new key to a variable. Each key is another one, as those of `uuidgen` are.
    fn sets_a_variable(&mut self, line: &str) -> bool {
        let name = line.strip_suffix("=$(uuidgen)");
        let name = name.filter(|name| !name.is_empty() && name.chars().all(is_of_a_name));
        if let Some(name) = name {
            self.keys += 1;
            let key = format!("key-{}-of-the-page", self.keys);
            self.variables.insert(name.to_owned(), key);
        }
        name.is_some()
    }

    /// Takes the words of one command off `rest`, with the variables filled in. There are none on an empty line.
    fn next_command(&self, rest: &mut &str) -> Result<Vec<String>, String> {
        let mut words = Vec::new();
        let mut word: Option<String> = None;
        while let Some(next) = take(rest) {
            match next {
                '\n' => break,
                ' ' => words.extend(word.take()),
                // The command goes on in the next line.
                '\\' if rest.starts_with('\n') => _ = take(rest),
                '\'' => {
                    let (text, after) = rest.split_once('\'').ok_or("a quote does not end")?;
                    word.get_or_insert_default().push_str(text);
                    *rest = after;
                }
                '"' => self.fill_in(rest, word.get_or_insert_default())?,
                _ if next.is_ascii_alphanumeric() || "-_./:=,%+@".contains(next) => {
                    word.get_or_insert_default().push(next);
                }
                _ => return Err(format!("outside quotes the tests do not know {next:?}")),
            }
        }
        words.extend(word);
        Ok(words)
    }

    /// Takes a text up to its closing double quote.
    fn fill_in(&self, rest: &mut &str, word: &mut String) -> Result<(), String> {
        while let Some(next) = take(rest) {
            match next {
                '"' => return Ok(()),
                '$' => {
                    let end = rest.find(|c| !is_of_a_name(c)).unwrap_or(rest.len());
                    let (name, after) = rest.split_at(end);
                    let value = self.variables.get(name);
                    word.push_str(value.ok_or_else(|| {
                        format!("nothing on the page before this sets `${name}`")
                    })?);
                    *rest = after;
                }
                '\\' | '`' => {
                    return Err(format!("in double quotes the tests do not know {next:?}"));
                }
                _ => word.push(next),
            }
        }
        Err("a quote does not end".to_owned())
    }
}

fn take(rest: &mut &str) -> Option<char> {
    let mut letters = rest.chars();
    let next = letters.next();
    *rest = letters.as_str();
    next
}

fn is_of_a_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}
