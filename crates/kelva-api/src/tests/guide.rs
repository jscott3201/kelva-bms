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

use self::page::{Page, Step, pages, pages_in, quoted};
use self::words::{Vocabulary, Words};
use super::support::*;

const COMMANDS: &str = "command-a-point.md";
const READING: &str = "read-points-and-follow-the-stream.md";

#[tokio::test(start_paused = true)]
async fn the_node_takes_what_the_pages_send_and_answers_as_they_show() {
    for page in pages() {
        scene::play(&page)
            .await
            .unwrap_or_else(|wrong| panic!("{wrong}"));
    }
}

#[tokio::test(start_paused = true)]
async fn the_node_takes_the_values_and_times_that_stand_in_the_words() {
    for page in pages() {
        scene::send_inline(&page)
            .await
            .unwrap_or_else(|wrong| panic!("{wrong}"));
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

/// The page with this text, which the reader can read.
fn read(text: &str) -> Page {
    Page::read("a-page.md", text).unwrap()
}

/// A block of `bash` that begins with this, and then asks for the supply air temperature. The answer has 14.25 °C.
fn ask(options: &str) -> String {
    let point = point(SUPPLY_AIR);
    format!("```bash\ncurl {options} http://127.0.0.1:{PORT}/api/v0/points/{point}\n```\n")
}

/// A block of `bash` that commands a point.
fn command(number: u8, key: &str, body: &serde_json::Value) -> String {
    format!(
        "```bash\ncurl http://127.0.0.1:{PORT}/api/v0/points/{}/commands -H 'Idempotency-Key: {key}' \\\n  \
         -H 'Content-Type: application/json' -d '{body}'\n```\n",
        point(number)
    )
}

fn answer(fields: &str) -> String {
    format!("```json\n{fields}\n```\n")
}

#[tokio::test(start_paused = true)]
async fn a_page_that_shows_what_the_node_does_not_do_fails_with_its_line() {
    let get = ask("");
    let good = get.clone()
        + &answer(
            r#""state": {"quality": "ok", "value": {"kind": "number", "number": 14.25}, "age_ms": 1}"#,
        );
    let stream = |options: &str| {
        format!("```bash\ncurl {options} http://127.0.0.1:{PORT}/api/v0/stream\n```\n")
    };
    let unknown_point = |status: u16| {
        answer(&format!(
            r#"{{"type": "https://kelva.example/errors/unknown_point", "code": "unknown_point", "status": {status}}}"#
        ))
    };
    let resumed = stream("-N -H 'Last-Event-ID: 4.1.1800000040000000'");
    let right = [&*good, &good, &stream("-N"), &resumed, &unknown_point(404)].concat();
    assert_eq!(scene::play(&read(&right)).await, Ok(()));

    let claims = [
        &*command(FAN, "one", &turn(true)),
        &answer(r#""id": "cl_1""#),
        &command(SETPOINT, "two", &to(21.0)),
        &answer(r#""id": "cl_1""#),
    ];
    for (text, line, wrong) in [
        // Fields of an answer.
        (get.clone() + &answer(r#""stat": 1"#), 5, "sends no `stat`"),
        (
            get.clone() + &answer(r#""state": {"qualty": "ok"}"#),
            5,
            "sends no `state.qualty`",
        ),
        (
            get.clone() + &answer(r#""state": {"quality": "good"}"#),
            5,
            "`state.quality` is \"good\" on the page, and the node sends \"ok\"",
        ),
        (
            get.clone() + &answer(r#""state": {"value": {"number": 14.5}}"#),
            5,
            "`state.value.number` is 14.5",
        ),
        (
            get.clone() + &answer(r#""state": {"age_ms": "1"}"#),
            5,
            "`state.age_ms` is \"1\"",
        ),
        (
            get.clone() + &answer(r#""at": "now""#),
            5,
            "`at` is \"now\"",
        ),
        (claims.concat(), 13, "`cl_1` is another claim here"),
        // A block after others that are right.
        (good.clone() + &answer(r#""stat": 1"#), 8, "sends no `stat`"),
        (
            good.clone() + &good + &ask("-H 'Colour: red'"),
            14,
            "takes no header `Colour`",
        ),
        // An answer to nothing, or to a request that was not sent.
        (answer(r#""stat": 1"#), 2, "no answer comes before this"),
        (
            format!("{good}<!-- untested: why -->\n{get}{}", answer("\"at\": 1")),
            12,
            "no answer comes before this",
        ),
        // Requests.
        (get.replace("points", "point"), 2, "the node refuses this"),
        (ask("-N"), 2, "a stream is followed with `curl -N`"),
        (stream(""), 2, "a stream is followed with `curl -N`"),
        (
            stream("-N -H 'Last-Event: 4.1.9'"),
            2,
            "takes no header `Last-Event`",
        ),
        (
            stream("-N -H 'Last-Event-ID: 4.1.9'"),
            2,
            "no event that was missed comes",
        ),
        // Refusals.
        (unknown_point(400), 2, "`status` is 400"),
        (
            answer(r#"{"type": "colour", "code": "colour"}"#),
            2,
            "say in `refuse`",
        ),
    ] {
        let found = scene::play(&read(&text)).await.expect_err(&text);
        let found = found.strip_prefix(&format!("a-page.md:{line}: "));
        let found = found.unwrap_or_else(|| panic!("{text}{:?}", found));
        assert!(found.contains(wrong), "{text}{found}");
    }
}

#[tokio::test(start_paused = true)]
async fn every_value_and_time_in_the_words_is_sent() {
    let commands = command(FAN, "one", &turn(true));
    let on = r#"`{"kind": "boolean", "boolean": true}`"#;
    let warm =
        r#"`{"kind": "number", "number": 21, "unit": {"code": "DEG_C", "scale": "absolute"}}`"#;
    let time = "`2027-01-15T10:00:00Z`";
    let right = format!("{commands}Take {on} or {warm}, until {time}, or {on} until {time}.\n");
    assert_eq!(scene::send_inline(&read(&right)).await, Ok(()));

    for wrong in [
        r#"`{"kind": "boolean", "value": true}`"#,
        &warm.replace("21", "45"),
        r#"`{"kind": "text", "text": "a"}`"#,
        r#"`{ "by": "Ada" }`"#,
        "`{id}`",
        "`2020-01-15T10:00:00Z`",
    ] {
        let text = format!("{commands}\nTake {on} until {time}.\n\nOr take {wrong}.\n");
        let found = scene::send_inline(&read(&text)).await.expect_err(wrong);
        assert!(found.starts_with("a-page.md:8: `"), "{found}");
    }
}

#[test]
fn a_table_with_a_word_too_many_or_too_few_fails() {
    let page = read(
        "| `quality` | |\n| --- | --- |\n| `ok` | |\n| `frozen` | |\n\n| `event_log.is` | |\n| --- | --- |\n| `lost` | |\n\n\
         | Message | |\n| --- | --- |\n| `snapshot` | |\n| gone | |\n\n| Colour | |\n| --- | --- |\n| `red` | |\n",
    );
    let wrong = words::wrong_tables(&page);
    for expected in [
        "a-page.md:1: `quality` is never `frozen`",
        "a-page.md:1: the table of `quality` has no `down`",
        "a-page.md:1: the table of `quality` has no `stale`",
        "a-page.md:6: `event_log.is` is never `lost`",
        "a-page.md:6: the table of `event_log.is` has no `all_stored`",
        "a-page.md:10: Message is never `gone`",
        "a-page.md:10: the table of Message has no `reset`",
        "a-page.md:15: say in `wrong_tables`",
    ] {
        let is_there = wrong.iter().any(|wrong| wrong.starts_with(expected));
        assert!(is_there, "{expected}\n{wrong:?}");
    }
    let right = wrong
        .iter()
        .filter(|wrong| wrong.contains("`ok`") || wrong.contains("`snapshot`"));
    assert_eq!(right.count(), 0, "{wrong:?}");
}

#[test]
fn a_page_that_leaves_out_a_figure_of_the_code_fails() {
    for (name, sentence) in [
        (COMMANDS, "Without it the claim lasts"),
        (READING, "A page has"),
    ] {
        let page = Page::read(name, "It says nothing.\n").unwrap();
        let wrong = words::wrong_figures(&page);
        let expected = format!("{name} does not say: {sentence}");
        let found = wrong.iter().filter(|wrong| wrong.starts_with(&expected));
        assert_eq!(found.count(), 1, "{wrong:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_ordinary_edit_of_a_page_passes() {
    let text = format!(
        "`curl` and `uuidgen` give `null`, `true`, `points.at`, `state.quality` and `a code\nspan`.\n\n\
         ```bash title=\"One point\"\n# Read it.\nKEY=$(uuidgen)\n  # Again.\n\
         curl http://127.0.0.1:{PORT}/api/v0/points\n```\n\n1. Say `at`,\n   and\n2. `next`.\n"
    );
    let page = read(&text);
    assert_eq!(words::unknown_words(&page), Vec::<String>::new());
    assert_eq!(page.requests().count(), 1);
    assert_eq!(scene::play(&page).await, Ok(()));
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
            "a-page.md:4: no block begins here",
        ),
        (
            format!("{reason}\nText.\n\n{unknown}"),
            "a-page.md:2: no block begins here",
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
            "<p>Ask <code>curl -N http://h:1/</code></p>\n",
            "a-page.md:1: a request or an answer",
        ),
        (
            "> ~~~bash\n> wget x\n> ~~~\n",
            "a-page.md:1: a request or an answer",
        ),
        (
            "Text.\n\n> ```bash\n> curl \\\n> http://h:1/\n> ```\n",
            "a-page.md:3: a block begins with ```",
        ),
        (
            "- ```json\n  \"at\": 1\n  ```\n",
            "a-page.md:1: a block begins with ```",
        ),
        (
            "The ``outcom`` says it.\n",
            "a-page.md:1: a block begins with ```",
        ),
        (
            "Text.\n\n`quality` | Meaning\n--- | ---\n`frozen` | It does not move.\n",
            "a-page.md:4: each row of a table",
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
fn a_backtick_without_another_one_fails_where_it_stands() {
    for (text, line) in [
        (
            "Good.\n\nThe `outcome is\n`outcom`.\n\nThe `at` and `on.\n",
            3,
        ),
        ("- `outcome` is\n  one\n- `at is\n- `on` too\n", 3),
        ("1. Look at `outcome`\n2. Look at `at\n3. Look `on`\n", 2),
        ("| `code` | |\n| --- | --- |\n| `at | |\n| `on` | |\n", 3),
        ("Say `at:\n```json\n\"at\": 1\n```\nand `on.\n", 1),
    ] {
        let found = wrong_with(text);
        let expected = format!("a-page.md:{line}: a backtick ");
        assert!(found.starts_with(&expected), "{text}\n{found}");
    }
}

#[test]
fn a_new_page_is_read_and_its_words_need_an_owner() {
    let folder = Folder::new();
    let file = folder.file();
    let folder = file.parent().unwrap();
    assert!(pages_in(folder).unwrap_err().ends_with("has no page"));
    assert!(pages_in(&folder.join("nowhere")).is_err());

    let text = "Look at `outcome` and `outcom`,\nand add `?limt=`.\n\n- `ends.at` and `state.at`\n";
    fs::write(folder.join("a-page.md"), text).unwrap();
    let all = pages_in(folder).unwrap();
    let [page] = &all[..] else { panic!("{all:?}") };
    let unknown = words::unknown_words(page);
    let expected = [
        "1: the API has no `outcom`",
        "1: the API has no `?limt=`",
        "4: the API has no `state.at`",
    ];
    assert_eq!(unknown.len(), expected.len(), "{unknown:?}");
    for (unknown, expected) in unknown.iter().zip(expected) {
        assert!(
            unknown.starts_with(&format!("a-page.md:{expected}")),
            "{unknown}"
        );
    }

    fs::write(folder.join("b-page.mdx"), text).unwrap();
    let wrong = pages_in(folder).unwrap_err();
    assert!(
        wrong.starts_with("b-page.mdx: the tests read only"),
        "{wrong}"
    );
}
