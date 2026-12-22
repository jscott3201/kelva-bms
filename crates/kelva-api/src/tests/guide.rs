//! The pages of the guide about the API. What they show is sent to the node and compared with what comes back, and
//! what they say is held against the code that decides it.
//!
//! Every page in their folder is read, so a new one is tested as well, or fails here until it can be. A change to a
//! page alone has to run this: `scripts/ci-lanes.sh` names the folder. `guide/README.md` says how to write a page so
//! that it is read, and how to keep a block out.

mod page;
mod scene;
mod shell;
mod words;

use std::fs;

use kelva_points::command::DEFAULT_LEASE;
use serde_json::json;

use self::page::{Page, Step, pages, pages_in, quoted};
use self::words::{Vocabulary, Words};
use super::support::*;

const COMMANDS: &str = "command-a-point.md";
const READING: &str = "read-points-and-follow-the-stream.md";

#[tokio::test(start_paused = true)]
async fn the_node_takes_what_the_pages_send_and_answers_as_they_show() {
    for page in pages() {
        scene::play(&page).await;
    }
}

/// Fails with everything that is wrong on the pages.
fn check(wrong: impl Fn(&Page) -> Vec<String>) {
    let wrong: Vec<_> = pages().iter().flat_map(wrong).collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_api_has_every_field_and_word_that_the_pages_name() {
    check(words::unknown_words);
}

#[test]
fn the_tables_on_the_pages_have_the_words_of_the_api() {
    check(words::wrong_tables);
}

#[test]
fn the_figures_on_the_pages_are_those_of_the_code() {
    check(words::wrong_figures);
}

/// Lists and sentences that give every word that there is.
#[test]
fn the_lists_on_the_pages_leave_nothing_out() {
    let (commands, reading) = (page::page(COMMANDS), page::page(READING));
    let list = commands.list_after("`ask_again_with` says which key comes next:");
    let known = Vocabulary::of(&commands).of_field("ask_again_with");
    assert_eq!(list, known, "{COMMANDS}, the keys to ask again with");

    let vocabulary = Vocabulary::of(&reading);
    let list = reading.list_after("When it is `not_all_stored`, these say why:");
    let known = vocabulary.fields_beside("not_all_stored");
    assert_eq!(list, known, "{READING}, why not all is stored");

    let prose = reading.prose();
    for (field, beginning) in [
        ("says", "A rule says "),
        ("sent_to_device", "says whether a write went to a device: "),
    ] {
        let sentence = prose.split_once(beginning);
        let sentence = sentence.unwrap_or_else(|| panic!("{READING} does not say: {beginning}"));
        let words: Words = quoted(sentence.1.split('.').next().unwrap()).collect();
        assert_eq!(words, vocabulary.of_field(field), "{READING}, {beginning}");
    }
}

/// The value of a point that is on or off, the time for an end, and the end that a command has without one.
#[tokio::test(start_paused = true)]
async fn the_node_takes_the_values_that_stand_in_the_words_about_commands() {
    let prose = page::page(COMMANDS).prose();
    let (_building, mut node) = Building::with_node().await;

    let value = quoted(&prose)
        .find(|quoted| quoted.starts_with('{'))
        .unwrap();
    let body = with(turn(true), "/value", serde_json::from_str(value).unwrap());
    let answer = node.command(FAN, "on", &body).await;
    assert_eq!(answer.status, 200, "{value}: {:?}", answer.json());
    let default = answer.json()["ends"]["after_ms"].clone();
    assert_eq!(default, json!(DEFAULT_LEASE.as_millis()));

    let time = |text: &str| text.parse::<jiff::Timestamp>().ok();
    let end = quoted(&prose)
        .find(|quoted| time(quoted).is_some())
        .unwrap();
    let body = with(to(21.0), "/ends", json!({"at": end}));
    let answer = node.command(SETPOINT, "until", &body).await;
    assert_eq!(answer.status, 200, "{end}: {:?}", answer.json());
    let ends_at = answer.json()["ends"]["at"].as_str().and_then(time);
    assert_eq!(ends_at, time(end));
}

/// What the reader says of a page with this text.
fn wrong_with(text: &str) -> String {
    Page::read("a-page.md", text).unwrap_err()
}

#[test]
fn a_command_that_the_reader_does_not_know_fails_with_its_line() {
    const URL: &str = "http://127.0.0.1:8470/api/v0/points";
    for (command, wrong) in [
        (format!("wget {URL}"), "no command `wget`"),
        ("KEY=$(date)".to_owned(), "do not know '$'"),
        ("KEY=one".to_owned(), "no command `KEY=one`"),
        (format!("curl {URL} | jq"), "do not know '|'"),
        (format!("curl {URL} # all"), "do not know '#'"),
        (format!("curl {URL}?limit=2"), "do not know '?'"),
        (format!("curl -s {URL}"), "the option `-s`"),
        (format!("curl -X POST {URL}"), "the option `-X`"),
        (format!("curl {URL} {URL}"), "a second address"),
        ("curl -N".to_owned(), "no address"),
        (format!("curl \"{URL}/{{a,b}}\""), "cannot read"),
        ("curl https://127.0.0.1:8470/api".to_owned(), "cannot read"),
        ("curl http://127.0.0.1:8470".to_owned(), "cannot read"),
        (format!("curl {URL} -H 'Accept'"), "gives no header"),
        (format!("curl {URL} -H 'Accept:'"), "gives no header"),
        (format!("curl {URL} -H"), "gives no header"),
        (format!("curl {URL} -d"), "no body"),
        (format!("curl {URL} -d @body.json"), "one `-d`"),
        (format!("curl {URL} -d a -d b"), "one `-d`"),
        (format!("curl {URL} -d '{{"), "a quote does not end"),
        (format!("curl \"{URL}"), "a quote does not end"),
        (format!("curl {URL} -H \"a: $KEY\""), "sets `$KEY`"),
        (format!("curl {URL} -H \"a: \\\"\""), "do not know '\\\\'"),
        // A space after the backslash ends the command there.
        (format!("curl \\ \n  {URL}"), "do not know '\\\\'"),
    ] {
        let found = wrong_with(&format!(
            "Text.\n\n1. Ask:\n\n   ```bash\n   {command}\n   ```\n"
        ));
        let line = found.strip_prefix("a-page.md:6: ");
        let line = line.unwrap_or_else(|| panic!("{command}: {found}"));
        assert!(line.contains(wrong), "{command}: {found}");
    }
}

#[test]
fn a_command_is_read_as_a_shell_and_curl_read_it() {
    let text = "```bash\nKEY=$(uuidgen)\n\ncurl 'http://h:1/a?b=1&c' \\\n  -H \"Key: <$KEY>\" -d '{\n \"a\": 1}'\n\
                curl -N http://h:1/\n```\n\n```bash\nKEY=$(uuidgen)\ncurl -H \"key:$KEY\" http://h:1/\n```\n";
    let page = Page::read("a-page.md", text).unwrap();
    let requests: Vec<_> = page.requests().collect();
    let [change, stream, other] = requests[..] else {
        panic!("{requests:?}")
    };
    assert_eq!((change.line, stream.line, other.line), (4, 7, 12));
    assert_eq!((&*change.host, &*change.target), ("h:1", "/a?b=1&c"));
    assert_eq!(change.body.as_deref(), Some("{\n \"a\": 1}"));
    assert!(stream.is_followed && !change.is_followed);
    let key = change.header("KEY").unwrap();
    assert!(key.starts_with('<') && !key.contains('$'), "{key}");
    assert_ne!(key, format!("<{}>", other.header("Key").unwrap()));
    // The node does not take a body as JSON that curl does not call so.
    assert!(
        change
            .bytes()
            .contains("\r\nContent-Type: application/x-www-form-urlencoded\r\n")
    );
}

#[test]
fn a_block_is_left_out_only_for_a_reason_and_right_before_it() {
    let unknown = "```bash\nwget x\n```\n";
    let marked = |mark: &str| format!("Text.\n\n{mark}\n{unknown}");
    let page = Page::read(
        "a-page.md",
        &marked("<!-- untested: needs a disk that is full -->"),
    );
    assert!(matches!(page.unwrap().steps[..], [Step::Skipped]));

    let reason = "<!-- untested: why -->";
    for (text, wrong) in [
        (marked("Text."), "a-page.md:5: "),
        (
            marked("<!-- untested -->"),
            "a-page.md:3: a block is skipped for a reason",
        ),
        (
            marked("<!-- untested: -->"),
            "a-page.md:3: a block is skipped for a reason",
        ),
        (
            marked("<!-- untested: why"),
            "a-page.md:3: a block is skipped for a reason",
        ),
        (
            marked(&format!("{reason}\n")),
            "a-page.md:4: the comment before this line",
        ),
        (
            format!("{reason}\nText.\n\n{unknown}"),
            "a-page.md:2: the comment before this line",
        ),
        (
            format!("Text.\n\n{reason}\n"),
            "a-page.md: the comment at the end",
        ),
        // It is for one block.
        (format!("{reason}\n{unknown}\n{unknown}"), "a-page.md:7: "),
    ] {
        let found = wrong_with(&text);
        assert!(found.starts_with(wrong), "{text}\n{found}");
    }
}

#[test]
fn a_block_that_nobody_would_test_fails() {
    for (text, wrong) in [
        (
            "```sh\ncurl http://h:1/\n```\n",
            "a-page.md:1: the tests read blocks of `bash`",
        ),
        (
            "```\ncurl http://h:1/\n```\n",
            "a-page.md:1: the tests read blocks of `bash`",
        ),
        (
            "~~~bash\ncurl http://h:1/\n~~~\n",
            "a-page.md:1: a request or an answer",
        ),
        (
            "Ask:\n\n    curl http://h:1/\n",
            "a-page.md:3: a request or an answer",
        ),
        (
            "```bash\ncurl http://h:1/\n",
            "a-page.md:1: this block does not end",
        ),
        (
            "```json\n{\"a\": 1,}\n```\n",
            "a-page.md:1: this is no JSON",
        ),
    ] {
        let found = wrong_with(text);
        assert!(found.starts_with(wrong), "{text}\n{found}");
    }
}

#[test]
fn a_new_page_is_read_and_its_figures_and_words_need_an_owner() {
    let folder = Folder::new();
    let file = folder.file();
    let folder = file.parent().unwrap();
    assert!(pages_in(folder).unwrap_err().ends_with("has no page"));
    assert!(pages_in(&folder.join("nowhere")).is_err());

    let text = "1. At most 12 streams, or\n13. Look at `outcome` and `outcom`, and add `?limt=`.\n\n| Colour | Use |\n| --- | --- |\n| `red` | |\n";
    fs::write(folder.join("a-page.md"), text).unwrap();
    let all = pages_in(folder).unwrap();
    let [page] = &all[..] else { panic!("{all:?}") };
    let figures = words::wrong_figures(page);
    let [first, second] = &figures[..] else {
        panic!("{figures:?}")
    };
    assert!(first.contains("At most 12 streams") && second.contains("or 13. Look"));
    let unknown =
        ["outcom", "?limt=", "red"].map(|word| format!("a-page.md: the API has no `{word}`"));
    assert_eq!(words::unknown_words(page), unknown);
    assert_eq!(words::wrong_tables(page).len(), 1);

    fs::write(folder.join("b-page.mdx"), text).unwrap();
    let wrong = pages_in(folder).unwrap_err();
    assert!(
        wrong.starts_with("b-page.mdx: the tests read only"),
        "{wrong}"
    );
}
